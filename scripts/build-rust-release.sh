#!/usr/bin/env bash
set -euo pipefail

# Build/package handoff for the final Rust gate.
#
# This script intentionally never compiles Rust. The final gate owns producing
# the Desktop binary and WASM input; this step only bindgens, copies, and
# packages those already-built files.

ROOT_DIR=$(CDPATH= cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)
TARGET_DIR=${CARGO_TARGET_DIR:-"$ROOT_DIR/target"}
if [[ "$TARGET_DIR" != /* ]]; then
  TARGET_DIR="$ROOT_DIR/$TARGET_DIR"
fi
RELEASE_DIR="$ROOT_DIR/release"
WEB_DIR="$ROOT_DIR/dist-web"
WASM_BINDGEN_VERSION=${WASM_BINDGEN_VERSION:-0.2.130}
OFFLINE=false

usage() {
  cat <<'USAGE'
Usage: scripts/build-rust-release.sh --offline

Package pre-built Rust Desktop and Web artifacts. The final gate must create:
  target/release/lilt[.exe]
  target/wasm32-unknown-unknown/release/lilt.wasm

The script does not compile Rust or fetch tools. It requires a cached
wasm-bindgen CLI matching WASM_BINDGEN_VERSION (default: 0.2.130).
Outputs:
  release/    Desktop binary, launchers, and release manifest
  dist-web/   wasm-bindgen Web bundle and static assets
USAGE
}

for argument in "$@"; do
  case "$argument" in
    --offline)
      OFFLINE=true
      ;;
    --help|-h)
      usage
      exit 0
      ;;
    *)
      echo "error: unknown argument: $argument" >&2
      usage >&2
      exit 2
      ;;
  esac
done

if [[ "$OFFLINE" != true ]]; then
  echo "error: --offline is required; this step only packages cached build outputs" >&2
  exit 2
fi

case "${RUST_RELEASE_PLATFORM:-$(uname -s)}" in
  MINGW*|MSYS*|CYGWIN*|Windows_NT|win32)
    DESKTOP_NAME="lilt.exe"
    ;;
  *)
    DESKTOP_NAME="lilt"
    ;;
esac

DESKTOP_INPUT="$TARGET_DIR/release/$DESKTOP_NAME"
WASM_INPUT="$TARGET_DIR/wasm32-unknown-unknown/release/lilt.wasm"
WASM_BINDGEN_BIN=${WASM_BINDGEN_BIN:-}
if [[ -z "$WASM_BINDGEN_BIN" ]]; then
  WASM_BINDGEN_BIN=$(command -v wasm-bindgen || true)
fi

fail() {
  echo "error: $1" >&2
  exit 1
}

fail_artifact() {
  echo "error: $1" >&2
  echo "       run the final Rust gate first, then retry this packaging step" >&2
  exit 1
}

[[ -f "$DESKTOP_INPUT" && -s "$DESKTOP_INPUT" ]] || fail_artifact "Desktop binary not found: $DESKTOP_INPUT"
[[ -f "$WASM_INPUT" && -s "$WASM_INPUT" ]] || fail_artifact "WASM binary not found: $WASM_INPUT"
[[ -n "$WASM_BINDGEN_BIN" && -x "$WASM_BINDGEN_BIN" ]] || fail "wasm-bindgen CLI not found in PATH; cache version $WASM_BINDGEN_VERSION or set WASM_BINDGEN_BIN"

BINDGEN_VERSION=$("$WASM_BINDGEN_BIN" --version)
if [[ "$BINDGEN_VERSION" != "wasm-bindgen $WASM_BINDGEN_VERSION" ]]; then
  echo "error: expected wasm-bindgen $WASM_BINDGEN_VERSION, got: $BINDGEN_VERSION" >&2
  exit 1
fi

STATIC_INPUT="$ROOT_DIR/assets"
[[ -d "$STATIC_INPUT" ]] || fail_artifact "Rust static asset directory not found: $STATIC_INPUT"

if [[ -e "$RELEASE_DIR" ]]; then
  fail "output directory already exists: $RELEASE_DIR (move it aside before packaging)"
fi
if [[ -e "$WEB_DIR" ]]; then
  fail "output directory already exists: $WEB_DIR (move it aside before packaging)"
fi

mkdir -p "$ROOT_DIR/.tmp"
STAGE_ROOT=$(mktemp -d "$ROOT_DIR/.tmp/rust-release.XXXXXX")
cleanup() {
  rm -rf "$STAGE_ROOT"
}
trap cleanup EXIT

STAGE_RELEASE="$STAGE_ROOT/release"
STAGE_DESKTOP="$STAGE_RELEASE/desktop"
STAGE_WEB="$STAGE_ROOT/dist-web"
mkdir -p "$STAGE_DESKTOP" "$STAGE_WEB/pkg" "$STAGE_WEB/assets"

cp "$DESKTOP_INPUT" "$STAGE_DESKTOP/$DESKTOP_NAME"
chmod +x "$STAGE_DESKTOP/$DESKTOP_NAME"

"$WASM_BINDGEN_BIN" \
  --target web \
  --out-dir "$STAGE_WEB/pkg" \
  --no-typescript \
  "$WASM_INPUT"

[[ -s "$STAGE_WEB/pkg/lilt.js" ]] || fail_artifact "wasm-bindgen did not produce $STAGE_WEB/pkg/lilt.js"
[[ -s "$STAGE_WEB/pkg/lilt_bg.wasm" ]] || fail_artifact "wasm-bindgen did not produce $STAGE_WEB/pkg/lilt_bg.wasm"
cp -R "$STATIC_INPUT"/. "$STAGE_WEB/assets/"

cat > "$STAGE_WEB/index.html" <<'HTML'
<!doctype html>
<html lang="zh-CN">
  <head>
    <meta charset="utf-8">
    <meta name="viewport" content="width=device-width, initial-scale=1">
    <title>Sollin</title>
  </head>
  <body>
    <script type="module">
      import init from './pkg/lilt.js';
      const root = document.createElement('div');
      root.id = 'main';
      document.body.append(root);
      await init();
    </script>
  </body>
</html>
HTML

cat > "$STAGE_RELEASE/run-desktop.sh" <<'SH'
#!/usr/bin/env sh
set -eu
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
case "$(uname -s)" in
  MINGW*|MSYS*|CYGWIN*) BINARY="$SCRIPT_DIR/desktop/lilt.exe" ;;
  *) BINARY="$SCRIPT_DIR/desktop/lilt" ;;
esac
if [ ! -x "$BINARY" ]; then
  echo "Rust Desktop binary is not launchable: $BINARY" >&2
  exit 1
fi
exec "$BINARY" "$@"
SH
chmod +x "$STAGE_RELEASE/run-desktop.sh"

cp "$ROOT_DIR/scripts/serve-rust-web.py" "$STAGE_RELEASE/serve-rust-web.py"

cat > "$STAGE_RELEASE/run-web.sh" <<'SH'
#!/usr/bin/env sh
set -eu
SCRIPT_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd)
PORT=${PORT:-4174}
exec python3 "$SCRIPT_DIR/serve-rust-web.py" --port "$PORT" --directory "$SCRIPT_DIR/../dist-web"
SH
chmod +x "$STAGE_RELEASE/run-web.sh"

cat > "$STAGE_RELEASE/manifest.json" <<JSON
{
  "schemaVersion": 1,
  "desktop": {
    "binary": "desktop/$DESKTOP_NAME",
    "unixCommand": "./release/run-desktop.sh",
    "windowsCommand": "release/desktop/lilt.exe"
  },
  "web": {
    "directory": "dist-web",
    "unixCommand": "./release/run-web.sh",
    "windowsCommand": "py -3 release/serve-rust-web.py --port 4174 --directory dist-web"
  },
  "rustProductionSelection": {
    "condition": "Select the Rust binary only after the final Rust gate and required platform checks pass",
    "command": "./release/run-desktop.sh"
  },
  "wasmBindgen": "$WASM_BINDGEN_VERSION"
}
JSON

cat > "$STAGE_RELEASE/README.txt" <<'DOC'
Lilt release preparation

Desktop and Web builds are produced by the standalone Lilt Rust project.

Commands
- Linux/macOS Desktop: ./release/run-desktop.sh
- Windows Desktop: release/desktop/lilt.exe
- Linux/macOS Web static server: ./release/run-web.sh (PORT defaults to 4174)
- Windows Web static server: py -3 release/serve-rust-web.py --port 4174 --directory dist-web
- Browser URL: http://127.0.0.1:4174/

The packaging script only reuses the final gate's existing Desktop and WASM outputs.
DOC

mv "$STAGE_RELEASE" "$RELEASE_DIR"
mv "$STAGE_WEB" "$WEB_DIR"

printf 'Rust release assets prepared:\n'
printf '  Desktop: %s\n' "$RELEASE_DIR/desktop/$DESKTOP_NAME"
printf '  Desktop command: %s\n' "$RELEASE_DIR/run-desktop.sh"
printf '  Web: %s\n' "$WEB_DIR"
printf '  Web command: %s\n' "$RELEASE_DIR/run-web.sh"
