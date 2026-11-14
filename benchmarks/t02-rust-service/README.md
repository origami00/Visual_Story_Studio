# T02 Rust Benchmark

See [TASK.md](TASK.md) for the exact task, allowed paths, contract and acceptance commands.

Run from this directory:

```powershell
cargo fmt --check
cargo test --all-targets
cargo clippy --all-targets -- -D warnings
```

This crate has no third-party dependencies and is isolated from the Visual Story Studio application. Each model must use a separate Worktree based on the same fixture commit.
