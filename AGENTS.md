# AGENTS.md

othersky is a Linux client for OpenAI's Skydive, written in Rust with [Rune](https://github.com/anomalyco/rune) for the interface. It runs on X11, and on Wayland with GNOME, KDE Plasma, Sway, Hyprland and Niri.

## Commands

```sh
cargo run --release -- --demo       # the interface with pretend answers
cargo build --release -p othersky
cargo fmt --check
cargo test --release --workspace
```

Test one part while you work, such as `cargo test --release -p othersky-engine`. The tests have four levels, from fast to slow:

| Level | Where | Run |
|---|---|---|
| The code | Beside the code, in each part | `cargo test --release --workspace` |
| One part on a hidden desktop | `crates/*/tests`, with a script beside it | [tests/x11.sh](tests/x11.sh) runs all of them, and the levels above and below |
| The whole app against a pretend Skydive | [tests/app](tests/app/README.md) | `tests/app/run.sh` |
| What only a real desktop can show, such as locking or unplugging | [tests/desktops](tests/desktops/README.md) | By hand, for an agent on a virtual machine |

To see for yourself that something works, use the [verify-othersky](.agents/skills/verify-othersky/SKILL.md) skill.

For a desktop change, start with the [end-to-end test plan](tests/desktops/README.md#choose-a-guide). Choose the matching checks and a disposable VM. Follow the [report format](tests/desktops/README.md#report-a-result). A missing test fixture leaves that observation unverified.

## Where things are

| Path | What it does |
|---|---|
| `src` | The interface: the sky, its cursor, notes, questions and settings |
| `src/app.rs` | What is true: on, muted, asking, whose click it was. Plain logic without windows or a clock |
| `src/windows.rs` | Opening, placing and focusing our windows |
| `src/controller.rs` | Joins the two to the engine, the keyboard and the settings file |
| `src/state.rs` | The one place that decides what the sky says |
| `crates/core` | The types that the parts share, and the log |
| `crates/desktops` | What is odd about each desktop, with the reason, in one file each |
| `crates/engine` | Runs a session and puts the other parts together |
| `crates/wire` | Skydive's messages, and [context.md](crates/wire/src/context.md), what we tell Skydive at the start |
| `crates/link` | The connection, voice and picture |
| `crates/account` | Sign-in and session offers |
| `crates/hands` | The mouse and keyboard, and what they may not touch |
| `crates/senses` | The screen, microphone and speakers |
| `crates/ink` | Notes and drawings on the screen |
| `crates/shortcuts` | The shortcuts that work from any app, and the lines in a desktop's config |
| `crates/away` | Whether the computer sleeps or the screen is locked |
| `crates/wake` | Start and stop by voice |
| `crates/planner` | Plan mode |
| `crates/pretend` | A pretend Skydive for tests |

Read [docs/architecture.md](docs/architecture.md) before you change how parts work together, and [docs/protocol.md](docs/protocol.md) before you change what is sent to Skydive.

## Rules

- Skydive decides what to do, and othersky carries it out. Don't add code or instructions for one phrase someone said.
- `context.md` describes what is there and what Skydive can't find out by itself. If something goes wrong once, fix the cause.
- Never use a real account, microphone or desktop in tests. Give each test its own temporary home folder.
- Never log what someone says, types or sees, or anything about their account. The only exception is `--log-words`, which they turn on themselves.
- Never ask for the name of the desktop. Add what differs to `Quirks` in `crates/desktops`, by what it means for othersky, and answer it for every desktop.
- Keep the reason for anything odd in a short comment. Most of it was learned from the live service.
- Rune animates every layout change. Use `motion::still` to stop that, and keep all timings in `src/motion.rs`.
- Words in the interface are short and plain.
