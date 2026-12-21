# CLAUDE.md

All rules for AI agents live in [AGENTS.md](AGENTS.md). Read it first; it is authoritative.

@AGENTS.md

## Claude-specific notes

- The Rust toolchain on the development machine was installed through Homebrew's keg-only
  `rustup`. If `cargo` is not on `PATH`, prefix commands with
  `export PATH=/opt/homebrew/opt/rustup/bin:$PATH`.
- Before starting work, read `PROGRESS.md` (latest session) and `TASKS.md` (next TODOs) so completed
  work is not repeated.
- After each major task: update `TASKS.md` statuses, append to `PROGRESS.md`, and record executed
  commands in `VERIFICATION.md`.
