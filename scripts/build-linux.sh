#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist-installers"
IMAGE_TAG="nodex-linux-builder:ubuntu24"
PLATFORM="${1:-linux/amd64}"
INCLUDE_APPIMAGE="${INCLUDE_APPIMAGE:-0}"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT_DIR/Cargo.toml" | head -n 1)"

mkdir -p "$DIST_DIR"

T_START="$(date +%s)"

# Ensure platform-independent frontend dist/ is built on the host
if [[ ! -f "$ROOT_DIR/apps/nodex-desktop/dist/index.html" ]]; then
  echo "==> [Linux] Building frontend dist/ on host..."
  (cd "$ROOT_DIR/apps/nodex-desktop" && npm install && npm run build)
fi

if ! docker image inspect "$IMAGE_TAG" >/dev/null 2>&1; then
  echo "==> [Linux] Building Docker image ($PLATFORM)..."
  docker build --platform "$PLATFORM" -t "$IMAGE_TAG" -f "$ROOT_DIR/docker/Dockerfile.linux-build" "$ROOT_DIR"
fi

BUNDLES="deb"
if [[ "$INCLUDE_APPIMAGE" == "1" ]]; then
  BUNDLES="deb,appimage"
fi

echo "==> [Linux] Building ($BUNDLES) inside container (single tauri build pass, cached Cargo registry & tauri-cli)..."
docker run --rm --platform "$PLATFORM" \
  -v "$ROOT_DIR:/workspace" \
  -v nodex-linux-cargo-cache:/usr/local/cargo/registry \
  -v nodex-linux-tauri-cli:/opt/tauri-cli \
  -e CARGO_TARGET_DIR=/workspace/target-linux \
  -e APPIMAGE_EXTRACT_AND_RUN=1 \
  -e BUNDLES="$BUNDLES" \
  -e VERSION="$VERSION" \
  "$IMAGE_TAG" bash -lc '
    set -euo pipefail
    TRIPLE="$(rustc -vV | sed -n "s/host: //p")"
    echo "Host triple: $TRIPLE"

    T0="$(date +%s)"
    if [[ ! -x /opt/tauri-cli/node_modules/.bin/tauri ]]; then
      mkdir -p /opt/tauri-cli
      npm --prefix /opt/tauri-cli install --no-save @tauri-apps/cli@^2.5.0
    fi
    T1="$(date +%s)"
    echo "--> [Timing] tauri-cli check/install: $((T1 - T0))s"
    TAURI_BIN="/opt/tauri-cli/node_modules/.bin/tauri"

    cargo build --release -p nodex-viewer -p nodex-host
    T2="$(date +%s)"
    echo "--> [Timing] sidecar cargo build:     $((T2 - T1))s"

    mkdir -p apps/nodex-desktop/src-tauri/binaries
    cp "$CARGO_TARGET_DIR/release/nodex-viewer" "apps/nodex-desktop/src-tauri/binaries/nodex-viewer-$TRIPLE"
    cp "$CARGO_TARGET_DIR/release/nodex-hostd" "apps/nodex-desktop/src-tauri/binaries/nodex-hostd-$TRIPLE"
    chmod +x "apps/nodex-desktop/src-tauri/binaries/nodex-viewer-$TRIPLE" "apps/nodex-desktop/src-tauri/binaries/nodex-hostd-$TRIPLE"

    cd apps/nodex-desktop
    "$TAURI_BIN" build \
      -c src-tauri/tauri.bundle.conf.json \
      --config "{\"build\":{\"beforeBuildCommand\":\"\"}}" \
      --bundles "$BUNDLES"
    T3="$(date +%s)"
    echo "--> [Timing] tauri build ($BUNDLES):       $((T3 - T2))s"

    mkdir -p /workspace/dist-installers
    DEB_FILE="$(find "$CARGO_TARGET_DIR/release/bundle/deb" -name "*_${VERSION}_*.deb" 2>/dev/null | head -n 1 || true)"
    if [[ -n "$DEB_FILE" ]]; then
      cp "$DEB_FILE" "/workspace/dist-installers/NodeX_${VERSION}_linux_amd64.deb"
    fi
    AI_FILE="$(find "$CARGO_TARGET_DIR/release/bundle/appimage" -name "*_${VERSION}_*.AppImage" 2>/dev/null | head -n 1 || true)"
    if [[ -n "$AI_FILE" ]]; then
      cp "$AI_FILE" "/workspace/dist-installers/NodeX_${VERSION}_linux_amd64.AppImage"
    fi
  '

T_END="$(date +%s)"
echo "==> [Timing] Total wall-clock time:   $((T_END - T_START))s"
echo "==> [Linux] Artifacts in $DIST_DIR:"
ls -lh "$DIST_DIR"
