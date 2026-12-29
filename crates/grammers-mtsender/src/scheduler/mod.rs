// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

//! Opt-in 3-lane priority request scheduler and Telegram RPC error classifier.
//!
//! Routing outbound MTProto calls through [`RequestScheduler`] provides:
//! - Structured RPC failure classification ([`RpcFailureKind`]) covering flood waits,
//!   premium flood waits, slowmode waits, expired file references, auth-key invalidation,
//!   DC migrations, transient server/network failures, and permanent errors.
//! - Per-method and global cooldown enforcement with bounded automatic retries.
//! - Priority lane ordering ([`RequestLane::Interactive`] > [`RequestLane::Media`] >
//!   [`RequestLane::Background`]) under a configurable in-flight concurrency budget.
//! - Clock injection ([`SchedulerClock`]) for deterministic, zero-sleep unit tests.

use std::cmp::Ordering as CmpOrdering;
use std::collections::{BinaryHeap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use grammers_mtproto::transport;
use tokio::sync::oneshot;

use crate::{InvocationError, RpcError};

#[cfg(test)]
mod tests;

/// Scheduling priority lane for outbound Telegram requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum RequestLane {
    /// Interactive user actions (login, send message, open chat, edit/delete).
    Interactive = 0,
    /// Media download/upload chunk requests.
    Media = 1,
    /// Background sync, profile prefetch, and history backfill.
    Background = 2,
}

/// Structured classification of a Telegram RPC or transport error.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RpcFailureKind {
    /// Standard rate limit (`FLOOD_WAIT_X`): caller must wait at least `seconds`.
    FloodWait {
        /// Wait duration requested by Telegram.
        seconds: u64,
    },
    /// Premium-tier rate limit (`FLOOD_PREMIUM_WAIT_X`): caller must wait at least `seconds`.
    FloodPremiumWait {
        /// Wait duration requested by Telegram.
        seconds: u64,
    },
    /// Per-chat slowmode wait (`SLOWMODE_WAIT_X`).
    SlowmodeWait {
        /// Wait duration in seconds.
        seconds: u64,
    },
    /// Cached `file_reference` expired and must be refreshed from the source message.
    FileReferenceExpired,
    /// Session/auth key is no longer valid and requires re-login.
    AuthKeyInvalid,
    /// Account or file lives on a different datacenter.
    MigrateDc {
        /// Target datacenter id.
        dc_id: i32,
    },
    /// Transient server/network issue eligible for bounded backoff retry.
    Transient,
    /// Permanent application/validation error (do not retry automatically).
    Permanent,
}

impl RpcFailureKind {
    /// Returns the flood-wait duration in seconds if this failure is a standard or premium flood wait.
    pub fn flood_wait_seconds(&self) -> Option<u64> {
        match *self {
            Self::FloodWait { seconds } | Self::FloodPremiumWait { seconds } => Some(seconds),
            _ => None,
        }
    }
}

/// Classifies a raw `(code, message)` pair (for example from a downstream wrapper error).
pub fn classify_code_and_message(code: i32, message: &str) -> RpcFailureKind {
    let msg = message.trim();
    if let Some(secs) = parse_trailing_u64(msg, "FLOOD_PREMIUM_WAIT_") {
        return RpcFailureKind::FloodPremiumWait {
            seconds: secs.max(1),
        };
    }
    if let Some(secs) = parse_trailing_u64(msg, "FLOOD_WAIT_") {
        return RpcFailureKind::FloodWait {
            seconds: secs.max(1),
        };
    }
    if let Some(secs) = parse_trailing_u64(msg, "SLOWMODE_WAIT_") {
        return RpcFailureKind::SlowmodeWait {
            seconds: secs.max(1),
        };
    }
    if msg.contains("FILE_REFERENCE_EXPIRED") || msg.contains("FILE_REFERENCE_INVALID") {
        return RpcFailureKind::FileReferenceExpired;
    }
    if msg.contains("AUTH_KEY_UNREGISTERED")
        || msg.contains("AUTH_KEY_INVALID")
        || msg.contains("SESSION_REVOKED")
        || msg.contains("SESSION_EXPIRED")
        || msg.contains("USER_DEACTIVATED")
    {
        return RpcFailureKind::AuthKeyInvalid;
    }
    for prefix in [
        "PHONE_MIGRATE_",
        "NETWORK_MIGRATE_",
        "USER_MIGRATE_",
        "FILE_MIGRATE_",
        "STATS_MIGRATE_",
    ] {
        if let Some(dc) = parse_trailing_u64(msg, prefix)
            && let Ok(dc_id) = i32::try_from(dc)
        {
            return RpcFailureKind::MigrateDc { dc_id };
        }
    }
    if code >= 500
        || code == -503
        || msg.contains("TIMEOUT")
        || msg.contains("RPC_CALL_FAIL")
        || msg.contains("INTERNAL")
        || msg.contains("WORKER_BUSY")
    {
        return RpcFailureKind::Transient;
    }
    RpcFailureKind::Permanent
}

/// Classifies a parsed [`RpcError`].
pub fn classify_rpc_error(err: &RpcError) -> RpcFailureKind {
    match err.name.as_str() {
        "FLOOD_PREMIUM_WAIT" => RpcFailureKind::FloodPremiumWait {
            seconds: u64::from(err.value.unwrap_or(1)).max(1),
        },
        "FLOOD_WAIT" => RpcFailureKind::FloodWait {
            seconds: u64::from(err.value.unwrap_or(1)).max(1),
        },
        "SLOWMODE_WAIT" => RpcFailureKind::SlowmodeWait {
            seconds: u64::from(err.value.unwrap_or(1)).max(1),
        },
        "PHONE_MIGRATE" | "NETWORK_MIGRATE" | "USER_MIGRATE" | "FILE_MIGRATE" | "STATS_MIGRATE" => {
            if let Some(val) = err.value
                && let Ok(dc_id) = i32::try_from(val)
            {
                RpcFailureKind::MigrateDc { dc_id }
            } else {
                RpcFailureKind::Permanent
            }
        }
        _ => classify_code_and_message(err.code, &err.name),
    }
}

/// Classifies an [`InvocationError`].
pub fn classify_invocation_error(err: &InvocationError) -> RpcFailureKind {
    match err {
        InvocationError::Rpc(rpc) => classify_rpc_error(rpc),
        InvocationError::Io(_) => RpcFailureKind::Transient,
        InvocationError::Transport(transport::Error::BadStatus { status: 404 }) => {
            RpcFailureKind::AuthKeyInvalid
        }
        InvocationError::Transport(transport::Error::BadStatus { status: 429 }) => {
            RpcFailureKind::FloodWait { seconds: 5 }
        }
        InvocationError::Transport(_) => RpcFailureKind::Transient,
        InvocationError::Session(_)
        | InvocationError::Deserialize(_)
        | InvocationError::Dropped(_)
        | InvocationError::InvalidDc
        | InvocationError::Authentication(_) => RpcFailureKind::Permanent,
    }
}

fn parse_trailing_u64(haystack: &str, prefix: &str) -> Option<u64> {
    let idx = haystack.find(prefix)?;
    let rest = &haystack[idx + prefix.len()..];
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() {
        return None;
    }
    digits.parse::<u64>().ok()
}

/// Error adapter trait allowing [`RequestScheduler`] to operate on [`InvocationError`],
/// [`RpcError`], or any downstream application error type.
pub trait SchedulableError {
    /// Classifies this error for scheduling, cooldowns, and retries.
    fn classify(&self) -> RpcFailureKind;

    /// Constructs an error representing an active cooldown exceeding `max_auto_flood_wait`.
    fn active_cooldown(wait_secs: u64) -> Self;
}

impl SchedulableError for RpcError {
    fn classify(&self) -> RpcFailureKind {
        classify_rpc_error(self)
    }

    fn active_cooldown(wait_secs: u64) -> Self {
        RpcError {
            code: 420,
            name: "FLOOD_WAIT".to_owned(),
            value: Some(u32::try_from(wait_secs.max(1)).unwrap_or(u32::MAX)),
            caused_by: None,
        }
    }
}

impl SchedulableError for InvocationError {
    fn classify(&self) -> RpcFailureKind {
        classify_invocation_error(self)
    }

    fn active_cooldown(wait_secs: u64) -> Self {
        InvocationError::Rpc(RpcError::active_cooldown(wait_secs))
    }
}

/// Clock and sleeper abstraction so scheduler tests never wait in real time.
pub trait SchedulerClock: Send + Sync + std::fmt::Debug {
    /// Current monotonic instant.
    fn now(&self) -> Instant;
    /// Sleeps for `duration`.
    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>>;
}

/// Production clock backed by [`std::time::Instant`] and `tokio::time::sleep`.
#[derive(Debug, Default)]
pub struct SystemClock;

impl SchedulerClock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        Box::pin(tokio::time::sleep(duration))
    }
}

/// Retry, flood-wait, and concurrency bounds enforced by [`RequestScheduler`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SchedulerPolicy {
    /// Maximum flood-wait duration the scheduler will automatically wait out.
    /// Waits longer than this return the error to the caller immediately while
    /// still recording the cooldown so subsequent calls don't spam the DC.
    pub max_auto_flood_wait: Duration,
    /// Maximum automatic retry attempts for flood-wait or transient errors.
    pub max_retries: u32,
    /// Base backoff for transient 5xx/timeout/IO errors (doubles per retry).
    pub transient_base_delay: Duration,
    /// Maximum concurrent in-flight operations across all priority lanes.
    /// Must be at least 1 (values of 0 are clamped to 1).
    pub max_in_flight: usize,
}

impl Default for SchedulerPolicy {
    fn default() -> Self {
        Self {
            max_auto_flood_wait: Duration::from_secs(60),
            max_retries: 3,
            transient_base_delay: Duration::from_millis(250),
            max_in_flight: 8,
        }
    }
}

/// Snapshot of scheduler counters for telemetry and tests.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SchedulerStats {
    /// Total requests executed (including retries).
    pub attempts: u64,
    /// Number of flood-wait pauses honored.
    pub flood_waits: u64,
    /// Total seconds slept due to flood waits.
    pub flood_wait_secs_total: u64,
    /// Number of transient retries performed.
    pub transient_retries: u64,
}

struct LaneWaiter {
    lane: RequestLane,
    seq: u64,
    tx: oneshot::Sender<LanePermit>,
}

impl PartialEq for LaneWaiter {
    fn eq(&self, other: &Self) -> bool {
        self.lane == other.lane && self.seq == other.seq
    }
}

impl Eq for LaneWaiter {}

impl PartialOrd for LaneWaiter {
    fn partial_cmp(&self, other: &Self) -> Option<CmpOrdering> {
        Some(self.cmp(other))
    }
}

impl Ord for LaneWaiter {
    fn cmp(&self, other: &Self) -> CmpOrdering {
        // BinaryHeap is a max-heap, so invert ordering: lower RequestLane and lower seq win.
        other
            .lane
            .cmp(&self.lane)
            .then_with(|| other.seq.cmp(&self.seq))
    }
}

struct LaneGateState {
    in_flight: usize,
    next_seq: u64,
    waiters: BinaryHeap<LaneWaiter>,
}

struct PriorityGate {
    max_in_flight: usize,
    state: Mutex<LaneGateState>,
}

impl std::fmt::Debug for PriorityGate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let in_flight = self.state.lock().map(|s| s.in_flight).unwrap_or(0);
        f.debug_struct("PriorityGate")
            .field("max_in_flight", &self.max_in_flight)
            .field("in_flight", &in_flight)
            .finish()
    }
}

/// The right to use one of the slots, given to the next waiter when dropped.
///
/// The permit itself is sent to the waiter. If the waiter is cancelled, the permit it already got
/// is dropped with it, so the slot is never lost.
struct LanePermit {
    /// Only `None` if another permit has the slot now.
    gate: Option<Arc<PriorityGate>>,
}

impl Drop for LanePermit {
    fn drop(&mut self) {
        while let Some(gate) = self.gate.take() {
            let waiter = {
                let mut state = gate.state.lock().unwrap();
                let waiter = state.waiters.pop();
                if waiter.is_none() {
                    state.in_flight = state.in_flight.saturating_sub(1);
                }
                waiter
            };
            // Not while locked: a permit that can't be sent comes back, to try with another waiter.
            if let Some(waiter) = waiter
                && let Err(mut unsent) = waiter.tx.send(LanePermit { gate: Some(gate) })
            {
                self.gate = unsent.gate.take();
            }
        }
    }
}

impl PriorityGate {
    fn new(max_in_flight: usize) -> Self {
        Self {
            max_in_flight: max_in_flight.max(1),
            state: Mutex::new(LaneGateState {
                in_flight: 0,
                next_seq: 0,
                waiters: BinaryHeap::new(),
            }),
        }
    }

    async fn acquire(self: &Arc<Self>, lane: RequestLane) -> LanePermit {
        let rx = {
            let mut state = self.state.lock().unwrap();
            if state.in_flight < self.max_in_flight {
                state.in_flight += 1;
                return LanePermit {
                    gate: Some(self.clone()),
                };
            }
            let seq = state.next_seq;
            state.next_seq += 1;
            let (tx, rx) = oneshot::channel();
            state.waiters.push(LaneWaiter { lane, seq, tx });
            rx
        };
        rx.await
            .expect("waiters are only removed to give them a permit")
    }
}

#[derive(Debug, Default)]
struct SchedulerState {
    /// Per-method cooldown deadlines (`method -> ready_at`).
    method_cooldowns: HashMap<String, Instant>,
    /// Global cooldown applied when a severe background flood wait occurs.
    global_cooldown: Option<Instant>,
    stats: SchedulerStats,
}

/// Flood-wait-respecting, priority-lane request scheduler.
#[derive(Debug, Clone)]
pub struct RequestScheduler {
    clock: Arc<dyn SchedulerClock>,
    policy: SchedulerPolicy,
    gate: Arc<PriorityGate>,
    state: Arc<Mutex<SchedulerState>>,
}

impl RequestScheduler {
    /// Creates a scheduler using [`SystemClock`] and [`SchedulerPolicy::default`].
    pub fn new() -> Self {
        Self::with_clock(Arc::new(SystemClock), SchedulerPolicy::default())
    }

    /// Creates a scheduler with an explicit clock and policy.
    pub fn with_clock(clock: Arc<dyn SchedulerClock>, policy: SchedulerPolicy) -> Self {
        Self {
            clock,
            gate: Arc::new(PriorityGate::new(policy.max_in_flight)),
            policy,
            state: Arc::new(Mutex::new(SchedulerState::default())),
        }
    }

    /// Returns a snapshot of scheduler counters.
    pub fn stats(&self) -> SchedulerStats {
        self.state.lock().unwrap().stats
    }

    /// Returns remaining cooldown for `method`, if any.
    pub fn remaining_cooldown(&self, method: &str) -> Option<Duration> {
        let now = self.clock.now();
        let state = self.state.lock().unwrap();
        let method_until = state.method_cooldowns.get(method).copied();
        let until = match (method_until, state.global_cooldown) {
            (Some(a), Some(b)) => Some(a.max(b)),
            (Some(a), None) => Some(a),
            (None, Some(b)) => Some(b),
            (None, None) => None,
        }?;
        until.checked_duration_since(now).filter(|d| !d.is_zero())
    }

    /// Records an external flood-wait cooldown for `method`.
    pub fn record_flood_wait(&self, method: &str, duration: Duration) {
        let until = self.clock.now() + duration;
        let mut state = self.state.lock().unwrap();
        state
            .method_cooldowns
            .entry(method.to_owned())
            .and_modify(|existing| {
                if until > *existing {
                    *existing = until;
                }
            })
            .or_insert(until);
    }

    /// Records a global cooldown affecting all methods.
    pub fn record_global_cooldown(&self, duration: Duration) {
        let until = self.clock.now() + duration;
        let mut state = self.state.lock().unwrap();
        state.global_cooldown = Some(match state.global_cooldown {
            Some(existing) => existing.max(until),
            None => until,
        });
    }

    /// Waits for `duration` using the scheduler's clock.
    pub async fn pause(&self, duration: Duration) {
        self.clock.sleep(duration).await;
    }

    /// Executes `operation` for `method` on `lane`, honoring priority lane ordering,
    /// active per-method/global cooldowns, and bounded flood-wait / transient retries.
    pub async fn execute<T, E, F, Fut>(
        &self,
        method: &str,
        lane: RequestLane,
        mut operation: F,
    ) -> Result<T, E>
    where
        E: SchedulableError,
        F: FnMut() -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let mut retries = 0u32;
        loop {
            if let Some(wait) = self.remaining_cooldown(method) {
                if wait > self.policy.max_auto_flood_wait {
                    return Err(E::active_cooldown(wait.as_secs().max(1)));
                }
                tracing::debug!(
                    method,
                    ?lane,
                    wait_ms = wait.as_millis() as u64,
                    "waiting for active flood-wait cooldown"
                );
                self.clock.sleep(wait).await;
            }

            let permit = self.gate.acquire(lane).await;
            {
                let mut state = self.state.lock().unwrap();
                state.stats.attempts += 1;
            }
            let outcome = operation().await;
            drop(permit);

            match outcome {
                Ok(value) => return Ok(value),
                Err(err) => {
                    let kind = err.classify();
                    if let Some(seconds) = kind.flood_wait_seconds() {
                        let wait = Duration::from_secs(seconds);
                        self.record_flood_wait(method, wait);
                        if seconds >= 30 && lane == RequestLane::Background {
                            self.record_global_cooldown(Duration::from_secs(seconds.min(10)));
                        }
                        if wait > self.policy.max_auto_flood_wait
                            || retries >= self.policy.max_retries
                        {
                            return Err(err);
                        }
                        {
                            let mut state = self.state.lock().unwrap();
                            state.stats.flood_waits += 1;
                            state.stats.flood_wait_secs_total += seconds;
                        }
                        retries += 1;
                        tracing::warn!(
                            method,
                            ?lane,
                            seconds,
                            attempt = retries,
                            "Telegram flood wait; sleeping before retry"
                        );
                        self.clock.sleep(wait).await;
                    } else if kind == RpcFailureKind::Transient && retries < self.policy.max_retries
                    {
                        let shift = retries.min(5);
                        let delay = self.policy.transient_base_delay * (1u32 << shift);
                        {
                            let mut state = self.state.lock().unwrap();
                            state.stats.transient_retries += 1;
                        }
                        retries += 1;
                        tracing::debug!(
                            method,
                            ?lane,
                            delay_ms = delay.as_millis() as u64,
                            attempt = retries,
                            "transient Telegram RPC error; backing off"
                        );
                        self.clock.sleep(delay).await;
                    } else {
                        return Err(err);
                    }
                }
            }
        }
    }
}

impl Default for RequestScheduler {
    fn default() -> Self {
        Self::new()
    }
}
