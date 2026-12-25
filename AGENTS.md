# Lilt project instructions

This repository is the standalone Rust and Dioxus application. Run Rust commands from this directory.

- Format check: `cargo fmt --check`
- Tests: `cargo test --offline --no-fail-fast`
- Release and platform gates: `.github/workflows/rust-final-gate.yml`
- Coverage contract: `.coverage-thresholds.json`

Keep persisted Sollin storage keys and paths stable until a deliberate data migration is designed; the new project name does not rename existing user data.
