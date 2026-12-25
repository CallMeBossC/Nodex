#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist-installers"
BIN_DIR="$ROOT_DIR/apps/nodex-desktop/src-tauri/binaries"
TRIPLE="aarch64-apple-darwin"
VERSION="0.1.0"

mkdir -p "$DIST_DIR" "$BIN_DIR"

echo "==> [macOS] Building release sidecars (nodex-viewer, nodex-hostd)..."
cd "$ROOT_DIR"
cargo build --release -p nodex-viewer -p nodex-host

cp "$ROOT_DIR/target/release/nodex-viewer" "$BIN_DIR/nodex-viewer-$TRIPLE"
cp "$ROOT_DIR/target/release/nodex-hostd" "$BIN_DIR/nodex-hostd-$TRIPLE"
chmod +x "$BIN_DIR/nodex-viewer-$TRIPLE" "$BIN_DIR/nodex-hostd-$TRIPLE"

echo "==> [macOS] Building frontend & Tauri .app bundle..."
cd "$ROOT_DIR/apps/nodex-desktop"
npm run build
npx tauri build -c src-tauri/tauri.bundle.conf.json --bundles app

APP_BUNDLE="$ROOT_DIR/target/release/bundle/macos/NodeX.app"
DMG_OUT="$DIST_DIR/NodeX_${VERSION}_macos_aarch64.dmg"

echo "==> [macOS] Ad-hoc signing NodeX.app bundle (binding Info.plist for macOS TCC)..."
codesign --force --deep --sign - "$APP_BUNDLE"

echo "==> [macOS] Packaging DMG via hdiutil (Finder-free, CI-safe)..."
STAGE_DIR="$(mktemp -d)"
cp -R "$APP_BUNDLE" "$STAGE_DIR/NodeX.app"
ln -s /Applications "$STAGE_DIR/Applications"
hdiutil create -volname "NodeX" -srcfolder "$STAGE_DIR" -ov -format UDZO "$DMG_OUT"
rm -rf "$STAGE_DIR"

echo "==> [macOS] Done: $DMG_OUT"
ls -lh "$DMG_OUT"
