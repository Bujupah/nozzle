#!/bin/zsh
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
NODE_BIN="/opt/homebrew/Cellar/node/26.15.1/bin/node"
if [[ ! -x "$NODE_BIN" ]]; then
  NODE_BIN="$(command -v node)"
fi
cd "$ROOT"
exec "$NODE_BIN" "$ROOT/node_modules/vite/bin/vite.js" --host 127.0.0.1 --port 1420 --strictPort
