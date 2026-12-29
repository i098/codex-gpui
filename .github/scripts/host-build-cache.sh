#!/usr/bin/env bash
set -euo pipefail
if [ -d /sccache ] && [ -w /sccache ]; then
  sccache --stop-server >/dev/null 2>&1 || true
  {
    echo "SCCACHE_DIR=/sccache"
    echo "SCCACHE_CACHE_SIZE=40G"
    echo "SCCACHE_GHA_ENABLED=false"
    echo "RUSTC_WRAPPER=sccache"
  } >>"$GITHUB_ENV"
  if ! SCCACHE_DIR=/sccache SCCACHE_CACHE_SIZE=40G SCCACHE_GHA_ENABLED=false sccache --start-server; then
    echo "RUSTC_WRAPPER=" >>"$GITHUB_ENV"
  fi
fi
