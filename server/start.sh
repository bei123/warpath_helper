#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")"
export PORT="${PORT:-8787}"
export UPDATE_DIR="${UPDATE_DIR:-$PWD/data/updates}"
export DATA_DIR="${DATA_DIR:-$PWD/data}"
if [ -n "${WARPATH_HTTP_PROXY:-${HTTPS_PROXY:-${HTTP_PROXY:-}}}" ]; then
  export HTTP_PROXY="${HTTP_PROXY:-${WARPATH_HTTP_PROXY:-$HTTPS_PROXY}}"
  export HTTPS_PROXY="${HTTPS_PROXY:-$HTTP_PROXY}"
  export NO_PROXY="${NO_PROXY:-127.0.0.1,localhost}"
  export NODE_USE_ENV_PROXY=1
fi
exec node server.js
