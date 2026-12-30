"""Extract every distinct inline <svg> from refs/*/*.spec.json into assets/icons/<name>.svg.

Icons are keyed by a hash of viewBox + path data, so the same glyph found on several screens
is written once. GPUI renders an svg as an alpha mask tinted with the text color, so
`currentColor` becomes black and presentation-only attributes are dropped. New glyphs print as
`unnamed-<key>`: add them to NAMES and re-run.

Run: python3 tools/extract/icons.py
"""

import hashlib
import json
import re
import urllib.parse
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
OUT = ROOT / "assets/icons"

NAMES = {
    # Navigation rail
    "c363adc23e": "home-filled",
    "d9ddcde39a": "home",
    "a0d5b02bf9": "space",
    "ee30e318e9": "scheduled",
    "92c861801e": "calendar-check",  # 26.1120 rail Scheduled
    "7b5de14ff5": "calendar-check-filled",
    "082e2e796c": "plugins",
    "42e7c49335": "explore",
    "da39a3ee5e": "code-review",
    "1a7ed673eb": "sites",
    # Sidebar header and window toolbar
    "929b3a0ff4": "codex-wordmark",
    "e06d40d7cb": "chevron-down-medium",
    "8c95f6018f": "bell",
    "1e0845ea5b": "search",
    "84d1b67a2a": "bell-unread",
    "ff58624875": "new-chat",
    "fb6a94331e": "arrow-left",  # Back; Forward is the same glyph mirrored (-scale-x-100)
    "d3e3e867e7": "sidebar",
    "915d9f4750": "new-tab",
    # Recents `Chat sidebar options` menu
    "86c54dea26": "sidebar-sort",
    "f72d23dd16": "sidebar-organize-project",
    "93f84c7e02": "sidebar-organize-connection",
    "d818a5d859": "sidebar-organize-list",
    # 26.1120: the sliders trigger, `Show`, the `Sort by` rows' icons, the 16 px check
    "c9ac6ba79f": "sidebar-options",
    "6569a854e3": "sidebar-show",
    "509836e10c": "sidebar-sort-updated",
    "5b00d8df34": "sidebar-sort-manual",
    "667e9c34aa": "menu-check-small",
    # Side panel file tab
    "6bc7af0319": "side-tab-file",
    # Home
    "6e15153969": "codex-logo",
    "9191379992": "close",
    "7fc26855c6": "folder",
    "3fe223bc62": "laptop",
    "42aceca2b3": "plus",
    "06481900bd": "permissions",
    "a3d37e2c0a": "chevron-down-small",
    "8bebc0cef1": "mic",
    "3dfa550c30": "voice",
    # Settings
    "e9b5b5cfbd": "settings-general",
    "059db4e82f": "settings-import",
    "8329e503b1": "settings-profile",
    "cc0f03532e": "arrow-up-right",
    "81e64a6d8c": "settings-appearance",
    "d8decddf8b": "settings-archived-chats",
    "afd69a119c": "settings-voice",
    "26c8f9f033": "settings-storage",
    "78193de9fb": "settings-configuration",
    "14114513f3": "settings-personalization",
    "81eff7fdf4": "settings-mini-pets",
    "159bf060d9": "settings-keyboard-shortcuts",
    "7c1c603063": "settings-usage",
    "1fabbd13a5": "settings-data-controls",
    "d4744ee918": "settings-plugins",
    "e0e3ccd75e": "settings-passwords",
    "105abcfbd1": "settings-computer-use",
    "880e0b0466": "settings-computer-history",
    "428176a014": "settings-appshots",
    "4ea75c08cb": "settings-browser",
    "705aa53ec7": "settings-cloud-computer",
    "a66f45b097": "settings-hooks",
    "98bb43b755": "settings-connections",
    "bc0456503e": "settings-codex-cloud",
    "af670f486f": "settings-legacy-codex-cloud",
    "c5875f3474": "settings-code-review",
    "8a5c66e76a": "settings-git",
    "c9e426407c": "settings-worktrees",
    "76d8980617": "chevron-down",
    "cc1b800935": "pencil",
    # Mobile setup features (26.1029)
    "cad0be165a": "mobile-notifications",
    "7fd15be3f3": "mobile-start",
    # 26.1120 desktop captures
    "e955aff562": "thread-rate",
    "4e03edc2bb": "thread-share",
    "4cb25aa0fa": "settings-mini-pets",
    "538a856fd8": "thread-terminal",
    "2e658bb2ab": "settings-import",
    "bdfa605c80": "settings-storage",
    "8f55498830": "settings-git",
    "fff391bdcb": "settings-data-controls",
    "7e1821694f": "customize-skills",
    "c9d56302bc": "sidebar-cmd-plugins",
    "746cac2ce8": "diff-rich-preview",
    "ca412ed19e": "diff-hide-imports",
    "9914eb50bb": "diff-find-search",
    "b3d29f8ab0": "diff-find-close",
    "786c7b072f": "code-copy",
    "ea9e99ac24": "code-block",
}

DROP = re.compile(r'\s(?:class|role|focusable|aria-[\w-]+|data-[\w-]+)="[^"]*"')


def key(svg: str) -> str:
    view_box = re.search(r'viewBox="([^"]*)"', svg)
    data = (view_box.group(1) if view_box else "") + "".join(re.findall(r' d="([^"]*)"', svg))
    return hashlib.sha1(data.encode()).hexdigest()[:10]


def clean(svg: str) -> str:
    # Masked <image> icons (e.g. Code Review) paint currentColor through an embedded svg: use it.
    inner = re.search(r'href="data:image/svg\+xml,([^"]*)"', svg)
    if inner:
        svg = urllib.parse.unquote(inner.group(1)).replace('fill="white"', 'fill="black"')
    svg = re.sub(r"currentcolor", "black", DROP.sub("", svg), flags=re.I)
    return svg.strip() + "\n"


def is_plugin_logo(node: dict) -> bool:
    classes = node.get("cls", "").split()
    return "rounded-2xs" in classes and "icon-leading" in classes


def main():
    OUT.mkdir(parents=True, exist_ok=True)
    written = {}
    for spec in sorted(ROOT.glob("refs/*/*.spec.json")):
        page = json.loads(spec.read_text())
        for node in page["nodes"]:
            svg = node.get("svg")
            if not svg or is_plugin_logo(node):
                continue
            k = key(svg)
            name = NAMES.get(k, f"unnamed-{k}")
            if "var(--accent-icon" in svg:
                name += "-" + spec.name.partition("@")[0]
                svg = re.sub(r'var\(--accent-icon[^"]*', page["rootVars"]["--color-accent"], svg)
            if name not in written:
                (OUT / f"{name}.svg").write_text(clean(svg))
                written[name] = spec.parent.name
    for name, screen in sorted(written.items()):
        print(f"{name}.svg  ({screen})")


if __name__ == "__main__":
    main()
