#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
DIST_DIR="$ROOT_DIR/dist-installers"
IMAGE_TAG="nodex-linux-builder:ubuntu24"
PLATFORM="${1:-linux/amd64}"
VERSION="0.1.0"

mkdir -p "$DIST_DIR"

# Ensure platform-independent frontend dist/ is built on the host
if [[ ! -f "$ROOT_DIR/apps/nodex-desktop/dist/index.html" ]]; then
  echo "==> [Linux] Building frontend dist/ on host..."
  (cd "$ROOT_DIR/apps/nodex-desktop" && npm install && npm run build)
fi

if ! docker image inspect "$IMAGE_TAG" >/dev/null 2>&1; then
  echo "==> [Linux] Building Docker image ($PLATFORM)..."
  docker build --platform "$PLATFORM" -t "$IMAGE_TAG" -f "$ROOT_DIR/docker/Dockerfile.linux-build" "$ROOT_DIR"
fi

echo "==> [Linux] Building .deb & .AppImage inside container (isolated CARGO_TARGET_DIR)..."
docker run --rm --platform "$PLATFORM" \
  -v "$ROOT_DIR:/workspace" \
  -e CARGO_TARGET_DIR=/workspace/target-linux \
  -e APPIMAGE_EXTRACT_AND_RUN=1 \
  "$IMAGE_TAG" bash -lc '
    set -euo pipefail
    TRIPLE="$(rustc -vV | sed -n "s/host: //p")"
    echo "Host triple: $TRIPLE"

    # Install @tauri-apps/cli into /opt/tauri-cli without touching host node_modules
    if [[ ! -x /opt/tauri-cli/node_modules/.bin/tauri ]]; then
      mkdir -p /opt/tauri-cli
      npm --prefix /opt/tauri-cli install --no-save @tauri-apps/cli@^2.5.0
    fi
    TAURI_BIN="/opt/tauri-cli/node_modules/.bin/tauri"

    cargo build --release -p nodex-viewer -p nodex-host
    mkdir -p apps/nodex-desktop/src-tauri/binaries
    cp "$CARGO_TARGET_DIR/release/nodex-viewer" "apps/nodex-desktop/src-tauri/binaries/nodex-viewer-$TRIPLE"
    cp "$CARGO_TARGET_DIR/release/nodex-hostd" "apps/nodex-desktop/src-tauri/binaries/nodex-hostd-$TRIPLE"
    chmod +x "apps/nodex-desktop/src-tauri/binaries/nodex-viewer-$TRIPLE" "apps/nodex-desktop/src-tauri/binaries/nodex-hostd-$TRIPLE"

    cd apps/nodex-desktop
    "$TAURI_BIN" build \
      -c src-tauri/tauri.bundle.conf.json \
      --config "{\"build\":{\"beforeBuildCommand\":\"\"}}" \
      --bundles deb

    mkdir -p /workspace/dist-installers
    DEB_FILE="$(find "$CARGO_TARGET_DIR/release/bundle/deb" -name "*.deb" | head -n 1)"
    if [[ -n "$DEB_FILE" ]]; then
      cp "$DEB_FILE" "/workspace/dist-installers/NodeX_0.1.0_linux_amd64.deb"
    fi

    # Also attempt AppImage (non-fatal if linuxdeploy download is blocked inside container)
    if "$TAURI_BIN" build \
      -c src-tauri/tauri.bundle.conf.json \
      --config "{\"build\":{\"beforeBuildCommand\":\"\"}}" \
      --bundles appimage; then
      AI_FILE="$(find "$CARGO_TARGET_DIR/release/bundle/appimage" -name "*.AppImage" | head -n 1 || true)"
      if [[ -n "$AI_FILE" ]]; then
        cp "$AI_FILE" "/workspace/dist-installers/NodeX_0.1.0_linux_amd64.AppImage"
      fi
    else
      echo "WARN: AppImage bundling failed (likely linuxdeploy network access); .deb succeeded."
    fi
  '

echo "==> [Linux] Artifacts in $DIST_DIR:"
ls -lh "$DIST_DIR"
