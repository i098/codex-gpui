#!/usr/bin/env bash
# Build codex-gpui-<version>-x86_64.AppImage from a release binary. Needs appimagetool on PATH.
# Usage: tools/appimage.sh <binary> <out.AppImage>
set -euo pipefail
cd "$(dirname "$0")/.."
bin=$(realpath "$1")
out=$(realpath -m "$2")
dir=$(mktemp -d)
trap 'rm -rf -- "$dir"' EXIT
chmod 755 "$dir" # appimagetool rejects the 0700 that mktemp makes
install -D "$bin" "$dir/usr/bin/codex-gpui"
cat >"$dir/codex-gpui.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Codex
Exec=codex-gpui
Icon=codex-gpui
Categories=Development;
DESKTOP
printf '#!/bin/sh\nexec "$APPDIR/usr/bin/codex-gpui" "$@"\n' >"$dir/AppRun"
chmod +x "$dir/AppRun"
# The 512x512 PNG inside the macOS icon (icns type ic09) is the Linux icon.
python3 - assets/app/AppIcon.icns "$dir/codex-gpui.png" <<'PY'
import struct, sys
data = open(sys.argv[1], 'rb').read()
i = 8
while i < len(data):
    kind, size = data[i:i + 4], struct.unpack('>I', data[i + 4:i + 8])[0]
    if kind == b'ic09':
        open(sys.argv[2], 'wb').write(data[i + 8:i + size])
        break
    i += size
else:
    sys.exit('AppIcon.icns has no 512x512 PNG')
PY
ARCH=x86_64 appimagetool "$dir" "$out"
