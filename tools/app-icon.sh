#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
build=$(mktemp -d)
trap 'rm -rf -- "$build"' EXIT
xcrun actool assets/app/AppIcon.icon --compile "$build" --app-icon AppIcon --platform macosx \
    --target-device mac --minimum-deployment-target 26.0 --include-all-app-icons \
    --output-partial-info-plist "$build/partial.plist" --output-format human-readable-text \
    --errors --warnings
xcrun assetutil --info "$build/Assets.car" | grep -q DarkAqua
cp "$build/Assets.car" assets/app/Assets.car
