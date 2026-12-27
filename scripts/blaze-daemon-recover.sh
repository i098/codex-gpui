#!/bin/sh
set -eu

home=${1:-${BLAZE_HOME:-$HOME/.cache/blaze}}
set -- "$home/v2/serve.lock" "$home/v2/profile/owner.lock"

holder() {
  [ -f "$1" ] || return 0
  read -r pid _ < "$1" || true
  case "${pid:-}" in
    ''|*[!0-9]*) return 0 ;;
  esac
  [ -r "/proc/$pid/stat" ] || {
    if kill -0 "$pid" 2>/dev/null; then
      printf '%s\n' "$pid"
    fi
    return 0
  }
  state=$(awk '{print $3}' "/proc/$pid/stat" 2>/dev/null || true)
  case "$state" in
    Z|'') ;;
    *) printf '%s\n' "$pid" ;;
  esac
}

stale=
for lock in "$@"; do
  [ -f "$lock" ] || continue
  pid=$(holder "$lock")
  if [ -n "$pid" ]; then
    printf 'blaze daemon pid %s is alive and holds %s; not removing it\n' "$pid" "$lock" >&2
    exit 1
  fi
  stale="$stale $lock"
done

if [ -z "$stale" ]; then
  printf 'no stale blaze daemon locks in %s/v2\n' "$home"
  exit 0
fi

stamp=$(date -u +%Y%m%dT%H%M%SZ)
for lock in $stale; do
  cp -p "$lock" "$lock.bak-$stamp"
  rm -f "$lock"
  printf 'removed stale %s (backup %s.bak-%s)\n' "$lock" "$lock" "$stamp"
done
