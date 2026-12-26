#!/usr/bin/env bash
# Live preview: watch the source, rebuild the single `parity` manifest binary with blaze,
# run it in fast mode against `refs/`, publish ref/port/diff PNGs + report metrics, and serve
# a page that polls and swaps changed images.
# Usage: scripts/live-preview.sh [port]   (default 18500)
# Env: LIVE_OUT (output dir), REFS_DIR (default refs), LIVE_SCREENS (comma-separated screen filter),
#      BLAZE_BIN (default blaze), PARITY_BIN (default target/debug/parity), LIVE_POLL (seconds).
set -u
REPO=$(cd "$(dirname "$0")/.." && pwd -P)
PORT=${1:-${LIVE_PORT:-18500}}
OUT=${LIVE_OUT:-/sdc-disk/tmp/cgx/live-preview}
REFS=${REFS_DIR:-refs}
BLAZE=${BLAZE_BIN:-blaze}
export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-/sdc-disk/tmp/cgx/cargo-targets/$(echo "$REPO" | tr / _ | sed 's/^_//')}
PARITY=${PARITY_BIN:-$CARGO_TARGET_DIR/debug/parity}
export PATH="$HOME/.local/bin:$HOME/.cargo/bin:$PATH"  # systemd --user starts with a minimal PATH
POLL=${LIVE_POLL:-2}
cd "$REPO" || exit 1
mkdir -p "$OUT/img" "$OUT/parity"
cp "$REPO/scripts/live-preview.html" "$OUT/index.html"

status() { # state
  python3 - "$1" "$OUT" "${BUILD_STARTED:-0}" "${LAST_OK:-0}" "${BUILD_SECS:-0}" <<'PY'
import json, os, sys
state, out, started, ok, secs = sys.argv[1:6]
log = ""
if state == "failed":
    log = open(out + "/build.log", errors="replace").read()[-12000:]

screens = []
report_path = os.path.join(out, "parity", "report.json")
if os.path.isfile(report_path):
    try:
        entries = json.load(open(report_path))
    except Exception:
        entries = []
    for e in entries:
        screen = e.get("screen", "")
        theme = e.get("theme", "")
        w = e.get("width", 0)
        h = e.get("height", 0)
        stem = f"{screen}-{theme}-{w}x{h}" if theme else screen
        imgs = {}
        for kind in ("ref", "port", "diff"):
            dst = os.path.join(out, "img", f"{stem}-{kind}.png")
            if os.path.isfile(dst):
                st = os.stat(dst)
                imgs[kind] = f"{int(st.st_mtime)}.{st.st_size}"
        diff_regions = e.get("diff_regions")
        regions = len(diff_regions) if isinstance(diff_regions, list) else (diff_regions if diff_regions is not None else 0)
        screens.append({
            "name": f"{screen} ({theme} {w}x{h})" if theme else screen,
            "id": stem,
            "outside": int(e.get("diff_px_outside_text", 0)),
            "text_pct": round(float(e.get("text_diff_ratio", 0.0)) * 100.0, 3),
            "regions": regions,
            "pass": bool(e.get("pass", False)),
            "mode": e.get("mode", "fast"),
            "imgs": imgs,
        })

d = {
    "state": state,
    "started": int(started),
    "last_ok": int(ok),
    "secs": int(secs),
    "screens": screens,
    "error": log,
}
json.dump(d, open(out + "/status.tmp", "w"))
os.replace(out + "/status.tmp", out + "/status.json")
PY
}

publish_images() {
  python3 - "$OUT" <<'PY'
import filecmp, json, os, shutil, sys
out = sys.argv[1]
pdir = os.path.join(out, "parity")
idir = os.path.join(out, "img")
report_path = os.path.join(pdir, "report.json")
if not os.path.isfile(report_path):
    sys.exit(0)
for e in json.load(open(report_path)):
    screen = e.get("screen", "")
    theme = e.get("theme", "")
    w = e.get("width", 0)
    h = e.get("height", 0)
    stem = f"{screen}-{theme}-{w}x{h}" if theme else screen
    for kind in ("ref", "port", "diff"):
        rel = e.get(f"{kind}_png")
        if not rel:
            continue
        src = os.path.join(pdir, rel)
        dst = os.path.join(idir, f"{stem}-{kind}.png")
        if os.path.isfile(src):
            if not (os.path.isfile(dst) and filecmp.cmp(src, dst, shallow=False)):
                shutil.copy2(src, dst)
PY
}

build() {
  BUILD_STARTED=$(date +%s); status building
  if ! "$BLAZE" build -p parity --bin parity >"$OUT/build.log" 2>&1; then
    BUILD_SECS=$(( $(date +%s) - BUILD_STARTED )); status failed; return
  fi
  local args=(--refs "$REFS" --out "$OUT/parity" --mode fast)
  if [ -n "${LIVE_SCREENS:-}" ]; then
    args+=(--screen "$LIVE_SCREENS")
  else
    args+=(--all)
  fi
  if ! "$PARITY" "${args[@]}" >>"$OUT/build.log" 2>&1; then
    BUILD_SECS=$(( $(date +%s) - BUILD_STARTED )); status failed; return
  fi
  publish_images
  LAST_OK=$(date +%s); BUILD_SECS=$((LAST_OK - BUILD_STARTED)); status ok
}

sig() {
  find crates assets fixtures Cargo.toml Cargo.lock -type f -not -path '*/target/*' \
    -printf '%T@ %p\n' 2>/dev/null | sha1sum
}

python3 -m http.server "$PORT" --bind 127.0.0.1 -d "$OUT" >/dev/null 2>&1 &
trap 'kill $!' EXIT
LAST_OK=0; BUILD_SECS=0
[ -f "$OUT/status.json" ] && LAST_OK=$(python3 -c "import json;print(json.load(open('$OUT/status.json')).get('last_ok',0))")
echo "serving http://127.0.0.1:$PORT from $OUT"
prev=""
while :; do
  cur=$(sig)
  if [ "$cur" != "$prev" ]; then
    prev=$cur
    build
    prev=$(sig) # edits made during the build trigger the next round only if they change the tree again
    [ "$prev" != "$cur" ] && prev=""
  fi
  sleep "$POLL"
done
