// Copyright 2020 - developers of the `grammers` project.
//
// Licensed under the Apache License, Version 2.0 <LICENSE-APACHE or
// https://www.apache.org/licenses/LICENSE-2.0> or the MIT license
// <LICENSE-MIT or https://opensource.org/licenses/MIT>, at your
// option. This file may not be copied, modified, or distributed
// except according to those terms.

use std::io;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use grammers_mtproto::transport;
use tokio::sync::Notify;

use super::*;

#[derive(Debug)]
struct FakeClock {
    now: Mutex<Instant>,
    sleeps: Mutex<Vec<Duration>>,
}

impl FakeClock {
    fn new() -> Self {
        Self {
            now: Mutex::new(Instant::now()),
            sleeps: Mutex::new(Vec::new()),
        }
    }

    fn slept(&self) -> Vec<Duration> {
        self.sleeps.lock().unwrap().clone()
    }
}

impl SchedulerClock for FakeClock {
    fn now(&self) -> Instant {
        *self.now.lock().unwrap()
    }

    fn sleep(&self, duration: Duration) -> Pin<Box<dyn Future<Output = ()> + Send + '_>> {
        *self.now.lock().unwrap() += duration;
        self.sleeps.lock().unwrap().push(duration);
        Box::pin(async {})
    }
}

fn rpc(code: i32, name: &str, value: Option<u32>) -> InvocationError {
    InvocationError::Rpc(RpcError {
        code,
        name: name.to_owned(),
        value,
        caused_by: None,
    })
}

#[test]
fn classifies_telegram_rpc_and_invocation_errors() {
    assert_eq!(
        classify_invocation_error(&rpc(420, "FLOOD_WAIT", Some(17))),
        RpcFailureKind::FloodWait { seconds: 17 }
    );
    assert_eq!(
        classify_invocation_error(&rpc(420, "FLOOD_PREMIUM_WAIT", Some(5))),
        RpcFailureKind::FloodPremiumWait { seconds: 5 }
    );
    assert_eq!(
        classify_invocation_error(&rpc(420, "SLOWMODE_WAIT", Some(12))),
        RpcFailureKind::SlowmodeWait { seconds: 12 }
    );
    assert_eq!(
        classify_invocation_error(&rpc(400, "FILE_REFERENCE_EXPIRED", None)),
        RpcFailureKind::FileReferenceExpired
    );
    assert_eq!(
        classify_invocation_error(&rpc(401, "AUTH_KEY_UNREGISTERED", None)),
        RpcFailureKind::AuthKeyInvalid
    );
    assert_eq!(
        classify_invocation_error(&InvocationError::Transport(transport::Error::BadStatus {
            status: 404
        })),
        RpcFailureKind::AuthKeyInvalid
    );
    assert_eq!(
        classify_invocation_error(&rpc(303, "PHONE_MIGRATE", Some(4))),
        RpcFailureKind::MigrateDc { dc_id: 4 }
    );
    assert_eq!(
        classify_invocation_error(&rpc(500, "INTERNAL", None)),
        RpcFailureKind::Transient
    );
    assert_eq!(
        classify_invocation_error(&InvocationError::Io(io::Error::new(
            io::ErrorKind::ConnectionReset,
            "reset"
        ))),
        RpcFailureKind::Transient
    );
    assert_eq!(
        classify_invocation_error(&rpc(400, "PEER_ID_INVALID", None)),
        RpcFailureKind::Permanent
    );
}

#[tokio::test]
async fn flood_wait_retries_and_isolates_method_cooldowns() {
    let clock = Arc::new(FakeClock::new());
    let scheduler = RequestScheduler::with_clock(clock.clone(), SchedulerPolicy::default());
    let calls = Arc::new(AtomicU32::new(0));

    let calls_inner = calls.clone();
    let result = scheduler
        .execute(
            "messages.sendMessage",
            RequestLane::Interactive,
            move || {
                let n = calls_inner.fetch_add(1, Ordering::SeqCst);
                async move {
                    if n == 0 {
                        Err(rpc(420, "FLOOD_WAIT", Some(4)))
                    } else {
                        Ok("sent")
                    }
                }
            },
        )
        .await;

    assert_eq!(result.unwrap(), "sent");
    assert_eq!(calls.load(Ordering::SeqCst), 2);
    assert_eq!(clock.slept(), vec![Duration::from_secs(4)]);
    let stats = scheduler.stats();
    assert_eq!(stats.attempts, 2);
    assert_eq!(stats.flood_waits, 1);
    assert_eq!(stats.flood_wait_secs_total, 4);

    // Cooldown isolation: recording a cooldown on method A does not delay method B.
    scheduler.record_flood_wait("messages.getHistory", Duration::from_secs(300));
    assert!(
        scheduler
            .remaining_cooldown("messages.getHistory")
            .is_some()
    );
    assert!(
        scheduler
            .remaining_cooldown("messages.sendMessage")
            .is_none()
    );
    let other: Result<&str, InvocationError> = scheduler
        .execute("messages.sendMessage", RequestLane::Interactive, || async {
            Ok("unaffected")
        })
        .await;
    assert_eq!(other.unwrap(), "unaffected");
}

#[tokio::test]
async fn excessive_flood_wait_aborts_and_preserves_cooldown() {
    let clock = Arc::new(FakeClock::new());
    let policy = SchedulerPolicy {
        max_auto_flood_wait: Duration::from_secs(10),
        ..SchedulerPolicy::default()
    };
    let scheduler = RequestScheduler::with_clock(clock.clone(), policy);

    let err = scheduler
        .execute("messages.getHistory", RequestLane::Background, || async {
            Err::<(), _>(rpc(420, "FLOOD_WAIT", Some(300)))
        })
        .await
        .unwrap_err();
    assert!(err.is("FLOOD_WAIT"));
    assert!(clock.slept().is_empty());

    // Subsequent call returns active cooldown immediately without invoking the closure.
    let second = scheduler
        .execute("messages.getHistory", RequestLane::Background, || async {
            panic!("must not invoke operation during excessive cooldown");
            #[allow(unreachable_code)]
            Ok::<(), InvocationError>(())
        })
        .await
        .unwrap_err();
    assert!(second.is("FLOOD_WAIT"));
}

#[tokio::test]
async fn transient_errors_back_off_exponentially_and_permanent_errors_do_not_retry() {
    let clock = Arc::new(FakeClock::new());
    let scheduler = RequestScheduler::with_clock(clock.clone(), SchedulerPolicy::default());
    let calls = Arc::new(AtomicU32::new(0));
    let calls_inner = calls.clone();

    let ok = scheduler
        .execute("messages.getDialogs", RequestLane::Interactive, move || {
            let n = calls_inner.fetch_add(1, Ordering::SeqCst);
            async move {
                if n < 2 {
                    Err(rpc(500, "INTERNAL", None))
                } else {
                    Ok(42)
                }
            }
        })
        .await
        .unwrap();
    assert_eq!(ok, 42);
    assert_eq!(
        clock.slept(),
        vec![Duration::from_millis(250), Duration::from_millis(500)]
    );

    let perm_calls = Arc::new(AtomicU32::new(0));
    let perm_inner = perm_calls.clone();
    let err = scheduler
        .execute(
            "messages.sendMessage",
            RequestLane::Interactive,
            move || {
                perm_inner.fetch_add(1, Ordering::SeqCst);
                async { Err::<(), _>(rpc(400, "CHAT_WRITE_FORBIDDEN", None)) }
            },
        )
        .await
        .unwrap_err();
    assert!(err.is("CHAT_WRITE_FORBIDDEN"));
    assert_eq!(perm_calls.load(Ordering::SeqCst), 1);
}

#[tokio::test]
async fn interactive_lane_preempts_queued_media_and_background_lanes() {
    let clock = Arc::new(FakeClock::new());
    let policy = SchedulerPolicy {
        max_in_flight: 1,
        ..SchedulerPolicy::default()
    };
    let scheduler = RequestScheduler::with_clock(clock, policy);

    let started = Arc::new(Notify::new());
    let release = Arc::new(Notify::new());
    let order = Arc::new(Mutex::new(Vec::<&'static str>::new()));

    // 1. Occupy the single in-flight slot with a blocking holder.
    let s1 = scheduler.clone();
    let started_clone = started.clone();
    let release_clone = release.clone();
    let order_holder = order.clone();
    let holder = tokio::spawn(async move {
        s1.execute("holder", RequestLane::Background, move || {
            let st = started_clone.clone();
            let rel = release_clone.clone();
            let ord = order_holder.clone();
            async move {
                ord.lock().unwrap().push("holder");
                st.notify_one();
                rel.notified().await;
                Ok::<(), InvocationError>(())
            }
        })
        .await
        .unwrap();
    });
    started.notified().await;

    // 2. Enqueue Background, Media, then Interactive while the slot is occupied.
    let mut handles = Vec::new();
    for (label, lane) in [
        ("background", RequestLane::Background),
        ("media", RequestLane::Media),
        ("interactive", RequestLane::Interactive),
    ] {
        let s = scheduler.clone();
        let ord = order.clone();
        handles.push(tokio::spawn(async move {
            s.execute(label, lane, move || {
                let ord = ord.clone();
                async move {
                    ord.lock().unwrap().push(label);
                    Ok::<(), InvocationError>(())
                }
            })
            .await
            .unwrap();
        }));
        tokio::task::yield_now().await;
    }

    // 3. Release the holder and verify priority order: interactive -> media -> background.
    release.notify_one();
    holder.await.unwrap();
    for h in handles {
        h.await.unwrap();
    }
    assert_eq!(
        *order.lock().unwrap(),
        vec!["holder", "interactive", "media", "background"]
    );
}

// The slot was given to a waiter with a message, and lost if the waiter was cancelled before it
// could read it. After `max_in_flight` of these, no request was ever sent again.
#[test]
fn cancelled_waiter_gives_back_its_slot() {
    fn poll<T>(future: Pin<&mut impl Future<Output = T>>) -> std::task::Poll<T> {
        let waker = std::task::Waker::noop();
        future.poll(&mut std::task::Context::from_waker(waker))
    }

    let gate = Arc::new(PriorityGate::new(1));
    let mut first = std::pin::pin!(gate.acquire(RequestLane::Media));
    let std::task::Poll::Ready(permit) = poll(first.as_mut()) else {
        panic!("the gate should be free");
    };
    let mut cancelled = Box::pin(gate.acquire(RequestLane::Interactive));
    let mut waiting = std::pin::pin!(gate.acquire(RequestLane::Media));
    assert!(poll(cancelled.as_mut()).is_pending());
    assert!(poll(waiting.as_mut()).is_pending());

    drop(permit);
    drop(cancelled);
    let std::task::Poll::Ready(permit) = poll(waiting.as_mut()) else {
        panic!("the slot was lost");
    };
    drop(permit);
    assert_eq!(gate.state.lock().unwrap().in_flight, 0);
}
