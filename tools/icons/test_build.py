import unittest

import numpy as np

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
