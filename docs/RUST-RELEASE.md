# Lilt Desktop and Web releases

Pull requests, pushes to `main`, and manual runs execute `.github/workflows/ci.yml` on GitHub-hosted `ubuntu-latest` runners. It checks formatting, Clippy, tests, and the Web/WASM build. A separate non-blocking `coverage` job runs `scripts/rust-coverage-gate.sh --self-test`, publishes the fail-closed gate report, and uploads it as an artifact.

Pushing a `v*` tag (or running the workflow manually) executes `.github/workflows/rust-final-gate.yml`. The tag must match the `Cargo.toml` version. The release gate runs formatting, tests, Clippy, desktop and WebAssembly builds, desktop startup, and Web routing, then packages `release/` and `dist-web/`. On `v*` tags it also creates `lilt-<tag>-linux-x86_64.tar.gz` with a `.sha256` checksum and publishes a GitHub Release.

Both workflows install Rust 1.100.1 and Clippy/rustfmt via `dtolnay/rust-toolchain`, and the release gate installs the pinned `wasm-bindgen` 0.2.130 CLI via `taiki-e/install-action`. The packaging script itself still does not compile Rust or download tools; it reuses the gate's built outputs.

After a successful build, `bash scripts/build-rust-release.sh --offline` packages the existing artifacts without compiling Rust:

- Desktop binary: `target/release/lilt` (`lilt.exe` on Windows)
- WebAssembly binary: `target/wasm32-unknown-unknown/release/lilt.wasm`
- Static assets: `assets/`
- Outputs: `release/` and `dist-web/`

The packaging script refuses to overwrite existing output directories. Move old generated outputs aside before packaging again.

Launch desktop with `./release/run-desktop.sh`; serve the Web build with `./release/run-web.sh` at `http://127.0.0.1:4174/` by default. Set `PORT` to choose another port.

## New project setup still needed

The in-app update and announcement services use `zhusha483611-glitch/lilt`. Publish releases there for update checks, and use issue #1 comments from `zhusha483611-glitch` for announcements.

The release archive name is `lilt-<tag>-linux-x86_64.tar.gz`, which does not include the `.AppImage` or `.deb` hints used by the Linux update link picker; update checks fall back to the release page. Add a matching asset name or rename the archive if direct Linux downloads are desired.

## Windows installer

`.github/workflows/windows-installer.yml` runs on GitHub-hosted `windows-latest` runners for `v*` tags and manual runs. It runs Clippy and tests, builds `target/release/lilt.exe`, packages it with Inno Setup into `dist-windows/Lilt-Setup-<version>-x64.exe`, and writes a `.sha256` checksum. The installer embeds Microsoft Edge WebView2 Evergreen Bootstrapper and installs the runtime silently only when it is missing.

Local Windows packaging uses the same scripts:

```powershell
.\scripts\build-windows-installer.ps1
```

The script requires Inno Setup 6 (`ISCC.exe`) and downloads the WebView2 bootstrapper into `scripts/MicrosoftEdgeWebView2Setup.exe` when it is absent. The installer installs per-user under `%LOCALAPPDATA%\Programs\Lilt` by default, creates Start Menu and optional Desktop shortcuts, and registers an uninstaller.

On `v*` tags the workflow uploads `Lilt-Setup-<version>-x64.exe` and its checksum to the GitHub Release. The installer filename ends with `.exe`, matching the Windows asset hint used by in-app update checks, so `download_url` points directly at the installer.
