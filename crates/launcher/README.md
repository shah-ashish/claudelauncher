# launcher

The Windows app. For now it still holds all of the screens, storage and process
code in `src/main.rs`; later steps move them into their own crates. It does not
use `domain` yet.

Run with `cargo run`. Test with `cargo test -p claude-accounts`.
