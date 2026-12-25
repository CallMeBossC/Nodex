#!/usr/bin/env bash
set -euo pipefail

export PATH="$HOME/.cargo/bin:$PATH"
ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist-installers"
BIN_DIR="$ROOT_DIR/apps/nodex-desktop/src-tauri/binaries"
TRIPLE="aarch64-apple-darwin"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"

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

echo "==> [macOS] Signing NodeX.app bundle (stable identity preserves macOS TCC permissions)..."
SIGN_ID="${NODEX_SIGN_IDENTITY:-}"
if [[ -z "$SIGN_ID" ]]; then
  SIGN_ID="$(security find-identity -v -p codesigning 2>/dev/null | grep -E 'Developer ID Application|Apple Development' | head -n 1 | sed -E 's/.*"([^"]+)".*/\1/' || true)"
fi
if [[ -z "$SIGN_ID" ]]; then
  SIGN_ID="-"
fi

sign_bundle() {
  local id="$1"
  echo "    Using signing identity: $id"
  codesign --force --sign "$id" "$APP_BUNDLE/Contents/MacOS/nodex-viewer"
  codesign --force --sign "$id" "$APP_BUNDLE/Contents/MacOS/nodex-hostd"
  codesign --force --sign "$id" "$APP_BUNDLE"
}

if [[ "$SIGN_ID" != "-" ]]; then
  if ! sign_bundle "$SIGN_ID"; then
    echo "WARNING: Signing with '$SIGN_ID' failed; falling back to ad-hoc signing (-)."
    codesign --force --deep --sign - "$APP_BUNDLE"
  fi
else
  codesign --force --deep --sign - "$APP_BUNDLE"
fi

echo "==> [macOS] Verifying NodeX.app signature..."
codesign --verify --deep --strict "$APP_BUNDLE"

echo "==> [macOS] Packaging DMG via hdiutil (Finder-free, CI-safe)..."
STAGE_DIR="$(mktemp -d)"
cp -R "$APP_BUNDLE" "$STAGE_DIR/NodeX.app"
ln -s /Applications "$STAGE_DIR/Applications"
hdiutil create -volname "NodeX" -srcfolder "$STAGE_DIR" -ov -format UDZO "$DMG_OUT"
rm -rf "$STAGE_DIR"

echo "==> [macOS] Done: $DMG_OUT"
ls -lh "$DMG_OUT"
