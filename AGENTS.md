# AGENTS.md

## Project
Profile Launcher: a Windows app (Rust, GPUI) that runs separate profiles of other apps.
The design and build plan are in [ARCHITECTURE.md](ARCHITECTURE.md).

## Current state
`crates/domain` holds the shared types and traits. `crates/storage`, `crates/platform`
and `crates/strategies` implement them. `crates/launcher` is the app, still in one
`main.rs`, supporting Claude only and not using the other crates yet.
The other crates in ARCHITECTURE.md are created in later steps.

## UI work
- Read [ui/README.md](ui/README.md) first: screens, user flow, rules and colors.
- Design files are in `ui/design/`. Match them, and update them when the design changes.
- "Add app" lists only apps installed on the user's computer.

## Before you change anything
- Read this file and the README.md of the crate you will edit.
- Work in one crate per task. If you need a second one, stop and say why.
- Branch from main: `task/<crate>-<short-name>`.

## Boundaries
- `domain` has no file, process or GPUI code.
- `ui` calls services only.
- Windows calls live only in `platform`.

## Contracts
- Traits and public types in `domain` are shared by everyone.
- Change them only in their own pull request, approved by the owner.

## Safety
- Never delete a folder the launcher did not create.
- Never overwrite a data file without going through a temporary file.
- Do not add a dependency without saying why.

## Done means
- `cargo fmt --check`, `cargo clippy -- -D warnings` and `cargo test --workspace` pass.
- New rules have tests.
- The pull request says what changed and what was not tested.

## Git
- Open a pull request. Do not push to main unless the owner asks for it.

Each crate also gets a short `README.md` covering its purpose, public interface and tests.
