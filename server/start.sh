#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export PORT="${PORT:-8787}"
export UPDATE_DIR="${UPDATE_DIR:-$PWD/data/updates}"
export DATA_DIR="${DATA_DIR:-$PWD/data}"
exec node server.js
