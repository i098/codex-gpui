import json
import unittest

import numpy as np
from PIL import Image

from tools.extract import icons
from tools.icons import build


class IconFitTest(unittest.TestCase):
    def test_rotated_twins_do_not_share_a_fitted_image(self):
        groups = build.aliases().values()
        for original, rotated in [
            ("diff-find-previous", "diff-find-next"),
            ("chevron-down", "import-history-up"),
            ("navigation-chevron-down", "navigation-chevron-right"),
        ]:
            with self.subTest(original=original):
                aliases = next(group for group in groups if original in group)
                self.assertNotIn(rotated, aliases)
                self.assertTrue(any(rotated in group for group in groups))

    def test_distinct_controls_do_not_share_a_fitted_image(self):
        groups = list(build.aliases().values())
        for first, second in [
            ("thread-share", "automation-share"),
            ("code-copy", "thread-copy"),
            ("settings-storage", "sidebar-organize-project"),
        ]:
            with self.subTest(first=first, second=second):
                aliases = next(group for group in groups if first in group)
                self.assertNotIn(second, aliases)
                self.assertTrue(any(second in group for group in groups))

    def test_all_static_capture_glyphs_have_installed_svgs(self):
        aliases = build.aliases()
        missing = {
            use["glyph"][0]: use["ref"].parent.name
            for use in build.read_uses()
            if use["glyph"] not in aliases
        }
        self.assertEqual(missing, {})
        for logo_key in ("50b1bd94cd", "5410521bf1", "8019a9b5d5"):
            self.assertNotIn(logo_key, icons.NAMES)

    def test_check_json_classifies_all_uses(self):
        cases = json.loads((build.ROOT / "tools/icons/check.json").read_text())
        self.assertEqual(len(cases), 1416)
        self.assertEqual(sum(c["name"] is None for c in cases), 0)
        self.assertEqual(sum(c["covered"] and not c["fitted"] for c in cases), 71)
        self.assertEqual(
            sum(c["covered"] and not c["fitted"] and "/sidebar/" in c["ref"] for c in cases),
            68,
        )
        self.assertEqual(sum(c["alt_bg"] for c in cases), 2)
        self.assertEqual(
            sum(not c["fitted"] and not c["covered"] and not c["alt_bg"] for c in cases),
            0,
        )
        self.assertEqual(sum(c["runtime"] for c in cases), 166)
        px_root = build.ROOT / "assets/icons/px"
        for entry in px_root.iterdir():
            name = entry.name.split("@", 1)[0].removesuffix("-flipx")
            if name in build.INDEPENDENT_DEFAULTS:
                continue
            self.assertTrue((build.ROOT / "assets/icons" / f"{name}.svg").is_file(), name)

    def test_sidebar_conflicts_match_dialog_overlay_exactly(self):
        root = build.ROOT
        cases = json.loads((root / "tools/icons/check.json").read_text())
        by_key_pos = {}
        for case in cases:
            if "/sidebar/" in case["ref"] or not case["fitted"]:
                continue
            by_key_pos.setdefault(
                (case["name"], case["w"], case["h"], case["color"], case["x"], case["y"]),
                case["ref"],
            )
        images = {}
        checked = 0
        for case in cases:
            if "/sidebar/" not in case["ref"] or case["fitted"]:
                continue
            exact_ref = by_key_pos[(case["name"], case["w"], case["h"], case["color"], case["x"], case["y"])]
            for path in (case["ref"], exact_ref):
                if path not in images:
                    images[path] = np.asarray(Image.open(root / path).convert("RGB"), dtype=np.int64)
            x, y = case["x"], case["y"]
            w = int(np.ceil(case["w"] * 2))
            h = int(np.ceil(case["h"] * 2))
            actual = images[case["ref"]][y:y + h, x:x + w]
            base = images[exact_ref][y:y + h, x:x + w]
            expected = (base * (255 - 0x22) + 127) // 255
            np.testing.assert_array_equal(actual, expected)
            checked += 1
        self.assertEqual(checked, 68)

    def test_one_image_over_three_backgrounds(self):
        rng = np.random.default_rng(20261229)
        alpha = np.arange(256).reshape(16, 16, 1)
        rgb = rng.integers(0, 256, (16, 16, 3))
        backgrounds = rng.integers(0, 256, (3, 16, 16, 3))
        rgb[7, 7] = [18, 125, 101]
        backgrounds[:, 7, 7] = [[183, 232, 121], [102, 29, 5], [0, 214, 75]]
        targets = (rgb * alpha + backgrounds * (255 - alpha) + 127) // 255
        ring = ((1, 1), (1, 1), (0, 0))
        occs = [
            {"crop": np.pad(target, ring), "bgpx": np.pad(bg, ring)}
            for target, bg in zip(targets, backgrounds, strict=True)
        ]
        a, color, margin = build.fit(occs, np.pad(alpha[:, :, 0], 1), 1)
        self.assertTrue((margin > 0).all())
        actual = (color * a[..., None] + backgrounds * (255 - a[..., None]) + 127) // 255
        np.testing.assert_array_equal(actual, targets)

    def test_same_background_cannot_produce_two_colors(self):
        bg = np.zeros((3, 3, 3), dtype=int)
        first = {"crop": bg, "bgpx": bg}
        second = {"crop": bg + 1, "bgpx": bg}
        _, _, margin = build.fit([first, second], np.ones((3, 3)), 1)
        self.assertLessEqual(margin.item(), 0)
