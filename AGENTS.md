# AGENTS.md

Instructions for coding agents working in this repository. Read this first, then follow
the links it gives for the task at hand.

## Coding agents

One set of instructions for every agent: this file, the documents it links, and the skills
in `.agents/skills/` (`new-project`, `feature`, `fix`, `audit`, `release`), each of which
loads the documents for its task.

| Agent | Reads | Skills from | QA selector (rule 9) |
| ----- | ----- | ----------- | -------------------- |
| Claude Code | `CLAUDE.md`, which imports this file | `.claude/skills`, a link to `.agents/skills` | `AskUserQuestion` |
| Codex | `AGENTS.md` | `.agents/skills` | `request_user_input` |
| Antigravity (`agy`) | `AGENTS.md` | `.agents/skills` | `ask_question` |
| Any other | `AGENTS.md` | its own skills path, if any | its question tool |

Scratch files (probe fixtures, measurement data, base builds) go in a temporary directory
outside the repository, never in it.

## Where to look

| You need to... | Read |
| -------------- | ---- |
| Build something from a request ("I want X") | [docs/agents/WORKFLOW.md](docs/agents/WORKFLOW.md) |
| Write or update the plan | [docs/agents/PLANNING.md](docs/agents/PLANNING.md), [docs/templates/PLAN.md](docs/templates/PLAN.md) |
| Know how code must be structured (always) | [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) |
| Know the crates and what may depend on what (a rule, checked by a gate) | [crates/README.md](crates/README.md), each crate's `README.md` |
| Know why something is the way it is | [docs/DECISIONS.md](docs/DECISIONS.md) |
| Know what TDLib has that is missing here | [docs/PARITY.md](docs/PARITY.md) |
| Audit the project | [docs/agents/AUDIT.md](docs/agents/AUDIT.md), [docs/templates/AUDIT.md](docs/templates/AUDIT.md) |
| Prepare a release | [docs/agents/RELEASE.md](docs/agents/RELEASE.md) |
| Find the last audit's results | [docs/AUDIT.md](docs/AUDIT.md) |

## Commands

```sh
scripts/gates.sh                 # all quality gates (fmt, typos, crates, deny, clippy x3, test x3, doc)
scripts/gates.sh quick           # fmt, clippy and test at the default level only
scripts/gates.sh test full       # one gate at one level: minimal | default | full
scripts/stress.sh 20             # every test binary 20x in parallel: catches flaky tests
scripts/coverage.sh              # coverage summary (cargo-llvm-cov)
scripts/measure.py -n 30 'a=CMD' 'b=CMD'   # time and peak memory, before vs after
```

Tools the gates need: `typos` (`cargo install typos-cli`), `cargo-deny`, Python 3
(`check_crates.py`, `measure.py`), `libsqlite3-dev`, and for coverage `cargo-llvm-cov`.

## Rules

These hold for every change. Details and reasons are in the linked docs.

1. **Quick gate before every commit, all gates before a push.** `scripts/gates.sh quick`
   (fmt, clippy and tests at the default level) must pass before each commit; the full
   `scripts/gates.sh` (every gate at every feature level, as CI runs them) runs once,
   before a push and before reporting a job done, never on each commit. Never skip or
   weaken a gate to get a commit through.
2. **The smallest possible commits.** Each commit is the smallest change that stands on
   its own: it builds, passes the quick gate, and carries its own tests and the docs it
   makes true, nothing else. Conventional Commits style. Stage files by name; never
   `git add -A`.
3. **Architecture is not optional.** Layers kept apart, the crate rules of
   [crates/README.md](crates/README.md), module folders with sibling `tests.rs`,
   `#![forbid(unsafe_code)]`, no panics on untrusted network/TL input, optional
   capabilities behind Cargo features passing at all three levels.
4. **Every bug fix has a regression test that fails without the fix.**
5. **Tests are isolated and deterministic**: temp dirs, never real `HOME` or live Telegram
   DCs (mark live DC tests `#[ignore]`); new tests pass `scripts/stress.sh 20`.
6. **Measure, don't guess**: performance changes come with before/after numbers.
7. **Dependencies**: latest maintained versions, minimal features, justified in
   [docs/DECISIONS.md](docs/DECISIONS.md), passing `cargo deny check`.
8. **Docs move with the code**: README, `docs/`, and `CHANGELOG.md` under `## [Unreleased]`.
9. **Ask in advance, in the QA selector**, whenever requirements or branch choice are open.
10. **Never without an explicit request**: push, tag, publish, open PRs, force-push,
    rewrite history, or touch anything outside the repository.
11. **Report honestly**: what was verified and how, with numbers; what wasn't; anything
    that went wrong.
12. **The docs are the single source of truth: no two may conflict.**
13. **Done means done.**
