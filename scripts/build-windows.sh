#!/usr/bin/env bash
set -euo pipefail

export PATH="/opt/homebrew/opt/llvm/bin:/opt/homebrew/opt/lld/bin:/opt/homebrew/bin:$HOME/.cargo/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist-installers"
BIN_DIR="$ROOT_DIR/apps/nodex-desktop/src-tauri/binaries"
TRIPLE="x86_64-pc-windows-msvc"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"

mkdir -p "$DIST_DIR" "$BIN_DIR"

echo "==> [Windows] Cross-compiling release sidecars for $TRIPLE via cargo-xwin..."
cd "$ROOT_DIR"
cargo xwin build --release --target "$TRIPLE" -p nodex-viewer -p nodex-host

cp "$ROOT_DIR/target/$TRIPLE/release/nodex-viewer.exe" "$BIN_DIR/nodex-viewer-$TRIPLE.exe"
cp "$ROOT_DIR/target/$TRIPLE/release/nodex-hostd.exe" "$BIN_DIR/nodex-hostd-$TRIPLE.exe"

echo "==> [Windows] Cross-packaging Tauri NSIS installer..."
cd "$ROOT_DIR/apps/nodex-desktop"
npx tauri build -c src-tauri/tauri.bundle.conf.json --runner cargo-xwin --target "$TRIPLE" --bundles nsis

NSIS_EXE="$(find "$ROOT_DIR/target/$TRIPLE/release/bundle/nsis" -name "*_${VERSION}_*.exe" | head -n 1)"
if [[ -z "$NSIS_EXE" ]]; then
  echo "ERROR: NSIS installer for version ${VERSION} not found!"
  exit 1
fi
OUT_EXE="$DIST_DIR/NodeX_${VERSION}_windows_x64-setup.exe"
cp "$NSIS_EXE" "$OUT_EXE"

echo "==> [Windows] Done: $OUT_EXE"
ls -lh "$OUT_EXE"
