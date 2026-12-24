#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
MODE="${1:-release}"

echo "==> Building MirrorBridge Desktop UI..."
cd "$ROOT_DIR/desktop"
[ -d node_modules ] || npm install
npm run build

echo "==> Running Rust unit & integration tests..."
cd "$ROOT_DIR/desktop/src-tauri"
cargo test

if [ "$MODE" = "release" ]; then
  echo "==> Building macOS release bundle (.app / .dmg)..."
  cd "$ROOT_DIR/desktop"
  npx tauri build
else
  echo "==> Building macOS debug binary..."
  cargo build --features custom-protocol
fi
