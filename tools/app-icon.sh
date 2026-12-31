#!/usr/bin/env bash
# Compile assets/app/AppIcon.icon (edited in Icon Composer) to assets/app/Assets.car.
# Needs macOS 26 or later with Xcode 26 or later: actool crashes on this icon on macOS 15.
set -euo pipefail
cd "$(dirname "$0")/.."
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
xcrun actool assets/app/AppIcon.icon --compile "$build" --app-icon AppIcon --platform macosx \
    --target-device mac --minimum-deployment-target 26.0 --include-all-app-icons \
    --output-partial-info-plist "$build/partial.plist" --output-format human-readable-text \
    --errors --warnings
# actool can exit 0 without output, or drop a look; neither may replace the committed file.
xcrun assetutil --info "$build/Assets.car" | grep -q DarkAqua
cp "$build/Assets.car" assets/app/Assets.car
