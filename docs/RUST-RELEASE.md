# Lilt Desktop and Web releases

From the Lilt project root, run the final gate in `.github/workflows/rust-final-gate.yml`. It checks formatting, tests, Clippy, desktop and WebAssembly builds, desktop startup, Web routing, and the coverage contract.

The workflow requires `wasm-bindgen` 0.2.130 to be preinstalled in the runner cache. It intentionally does not download or build that tool.

After a successful build, `bash scripts/build-rust-release.sh --offline` packages the existing artifacts without compiling Rust:

- Desktop binary: `target/release/lilt` (`lilt.exe` on Windows)
- WebAssembly binary: `target/wasm32-unknown-unknown/release/lilt.wasm`
- Static assets: `assets/`
- Outputs: `release/` and `dist-web/`

The packaging script refuses to overwrite existing output directories. Move old generated outputs aside before packaging again.

Launch desktop with `./release/run-desktop.sh`; serve the Web build with `./release/run-web.sh` at `http://127.0.0.1:4174/` by default. Set `PORT` to choose another port.

## New project setup still needed

The in-app update and announcement services use `zhusha483611-glitch/lilt`. Publish releases there for update checks, and use issue #1 comments from `zhusha483611-glitch` for announcements.
