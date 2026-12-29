import json
import math
import pathlib
import random
import sys
import tempfile
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import check_ref_versions as gate
from extract.icons import key

REPO_ROOT = pathlib.Path(__file__).resolve().parent.parent


def write_json(path, value):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(json.dumps(value, indent=2) + "\n", encoding="utf-8")


def write_text(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text, encoding="utf-8")


def make_fixture(root, app_version="26.1120", refs_dir="refs", screens=None, legacy_count=1, positioned=2):
    if screens is None:
        screens = [
            {"name": "home", "status": "wired", "themes": ["dark", "light"], "sizes": ["1280x832"]},
            {"name": "sidebar", "status": "unwired", "themes": ["dark"], "sizes": ["1440x900"]},
        ]
    manifest_screens = []
    check_cases = []
    for screen in screens:
        screen_dir = root / refs_dir / screen["name"]
        screen_dir.mkdir(parents=True, exist_ok=True)
        count = 0
        for theme in screen["themes"]:
            for size in screen["sizes"]:
                png_name = f"{theme}@{size}.png"
                (screen_dir / png_name).write_bytes(b"png")
                count += 1
                check_cases.append({"ref": f"{refs_dir}/{screen['name']}/{png_name}"})
        manifest_screens.append({
            "name": screen["name"],
            "status": screen["status"],
            "png_count": count,
            "themes": sorted(screen["themes"]),
            "sizes": sorted(screen["sizes"]),
            "source_prefixes": [],
            "issues": [],
        })
    (root / refs_dir / "interactions").mkdir(parents=True, exist_ok=True)
    write_json(
        root / "crates/parity/manifest.json",
        {
            "schema_version": 1,
            "refs_dir": refs_dir,
            "app_version": app_version,
            "screens": manifest_screens,
        },
    )
    legacy_readers = []
    if legacy_count > 0:
        lines = "\n".join(f'let p{i} = "refs-26.1029/home/dark@1280x832.png";' for i in range(legacy_count))
        write_text(root / "crates/app/tests/legacy.rs", lines + "\n")
        legacy_readers.append({
            "path": "crates/app/tests/legacy.rs",
            "ref_dir": "refs-26.1029",
            "count": legacy_count,
            "reason": "fixture legacy reader",
            "owner": "fixture owner",
        })
    for idx in range(positioned):
        icon = root / f"assets/icons/px/home@32x32/ffffffff@{idx}_{idx + 1}.png"
        icon.parent.mkdir(parents=True, exist_ok=True)
        icon.write_bytes(b"png")
    write_json(root / "tools/icons/check.json", check_cases)
    write_json(
        root / "tools/ref_versions_allowlist.json",
        {
            "non_screen_ref_dirs": ["interactions"],
            "max_positioned_icon_files": positioned,
            "legacy_ref_readers": legacy_readers,
        },
    )


class RefVersionsGateTest(unittest.TestCase):
    def test_real_repository_passes(self):
        errors, summary = gate.check_repo(REPO_ROOT)
        self.assertEqual(errors, [])
        self.assertEqual(summary["app_version"], "26.1120")
        self.assertEqual(summary["refs_dir"], "refs")
        self.assertEqual(summary["screens"], 29)
        self.assertEqual(summary["legacy_readers"], 0)

    def test_positioned_images_have_a_fitted_use(self):
        icons = REPO_ROOT / "assets/icons"
        glyphs = {p.stem: key(p.read_text()) for p in icons.glob("*.svg")}
        cases = gate.load_json(REPO_ROOT / gate.CHECK_JSON_PATH)
        fitted = {
            (glyphs[c["name"]], c["flip"], f'{math.ceil(2*c["w"])}x{math.ceil(2*c["h"])}',
             f'{c["color"]}@{c["x"]}_{c["y"]}.png')
            for c in cases if c["name"] and c["fitted"]
        }
        for path in (icons / "px").glob("*/*@*.png"):
            name, size = path.parent.name.rsplit("@", 1)
            use = (glyphs[name.removesuffix("-flipx")], name.endswith("-flipx"), size, path.name)
            self.assertIn(use, fitted, str(path.relative_to(REPO_ROOT)))

    def test_files_find_shows_first_selected_match(self):
        capture = REPO_ROOT / "refs/files-find/dark@1280x832"
        controls = gate.load_json(capture.with_suffix(".controls.json"))
        buttons = {c["label"] for c in controls if c["tag"] == "button"}
        self.assertLessEqual({"notes.txt", "Add to chat", "Edit"}, buttons)
        self.assertNotIn("Update available", buttons)
        self.assertIn("Find in file", [c["label"] for c in controls if c["tag"] == "input"])
        spec = gate.load_json(capture.with_suffix(".spec.json"))
        self.assertLessEqual({"the", "1 / 5 results"}, {t["text"] for t in spec["texts"]})

    def test_rejects_patch_crop_asset_and_loader(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            make_fixture(root)
            crop = root / "assets/icons/px/patch-terminal/dark@1280x832@1_2.png"
            crop.parent.mkdir(parents=True, exist_ok=True)
            crop.write_bytes(b"png")
            write_text(root / "crates/ui/src/thread.rs", 'fn paint_patches() { let _ = "icons/px/patch-terminal"; }\n')
            errors, _ = gate.check_repo(root)
            self.assertTrue(any("forbidden patch crop asset" in e for e in errors), errors)
            self.assertTrue(any("forbidden patch crop loader reference" in e for e in errors), errors)

    def test_rejects_new_and_drifted_legacy_ref_readers(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            make_fixture(root, legacy_count=2)
            write_text(root / "crates/app/tests/new_reader.rs", 'const R: &str = "refs-26.1007/home/a.png";\n')
            errors, _ = gate.check_repo(root)
            self.assertTrue(any("unexpected legacy ref reference" in e and "new_reader.rs" in e for e in errors), errors)
            (root / "crates/app/tests/new_reader.rs").unlink()
            write_text(root / "crates/app/tests/legacy.rs", 'let a = "refs-26.1029/home/a.png";\n')
            errors, _ = gate.check_repo(root)
            self.assertTrue(any("legacy.rs has 1 legacy ref references, allowlist expects 2" in e for e in errors), errors)
            (root / "crates/app/tests/legacy.rs").write_text('let a = "refs/home/a.png";\n', encoding="utf-8")
            errors, _ = gate.check_repo(root)
            self.assertTrue(any("stale legacy allowlist entry" in e for e in errors), errors)

    def test_rejects_manifest_mismatch_and_unmanifested_dir(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            make_fixture(root)
            (root / "refs/extra-screen").mkdir(parents=True)
            manifest = json.loads((root / "crates/parity/manifest.json").read_text())
            manifest["screens"][0]["png_count"] = 99
            manifest["app_version"] = "invalid"
            write_json(root / "crates/parity/manifest.json", manifest)
            errors, _ = gate.check_repo(root)
            self.assertTrue(any("app_version must match N.N" in e for e in errors), errors)
            self.assertTrue(any("png_count is 99" in e for e in errors), errors)
            self.assertTrue(any("unmanifested directories: ['extra-screen']" in e for e in errors), errors)

    def test_rejects_missing_icon_target_and_extra_positioned_icon(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            make_fixture(root, positioned=1)
            write_json(root / "tools/icons/check.json", [{"ref": "refs/home/missing.png"}])
            extra = root / "assets/icons/px/home@32x32/ffffffff@99_100.png"
            extra.write_bytes(b"png")
            errors, _ = gate.check_repo(root)
            self.assertTrue(any("missing target refs/home/missing.png" in e for e in errors), errors)
            self.assertTrue(any("exceeding allowlist limit 1" in e for e in errors), errors)

    def test_rejects_wrong_check_json_prefix(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = pathlib.Path(tmp)
            make_fixture(root)
            write_json(root / "tools/icons/check.json", [{"ref": "refs-26.1007/home/dark@1280x832.png"}])
            errors, _ = gate.check_repo(root)
            self.assertTrue(any("ref prefix 'refs-26.1007'" in e for e in errors), errors)

    def test_seeded_property_over_synthetic_repos(self):
        rng = random.Random(20261228)
        all_themes = ["dark", "light"]
        all_sizes = ["1280x832", "1440x900"]
        faults = ("none", "patch_asset", "legacy_file", "png_count", "unmanifested_dir", "positioned_plus_one")
        for case_idx in range(50):
            with tempfile.TemporaryDirectory() as tmp:
                root = pathlib.Path(tmp)
                app_version = f"26.{1100 + rng.randrange(0, 90)}"
                refs_dir = "refs" if case_idx % 2 == 0 else "refs_alt"
                screen_count = rng.randint(1, 4)
                screens = [
                    {
                        "name": f"screen-{i}",
                        "status": rng.choice(["wired", "unwired"]),
                        "themes": sorted(rng.sample(all_themes, rng.randint(1, 2))),
                        "sizes": sorted(rng.sample(all_sizes, rng.randint(1, 2))),
                    }
                    for i in range(screen_count)
                ]
                legacy_count = rng.randint(0, 3)
                positioned = rng.randint(0, 3)
                make_fixture(root, app_version, refs_dir, screens, legacy_count, positioned)
                fault = faults[case_idx % len(faults)]
                if fault == "patch_asset":
                    p = root / f"assets/icons/px/patch-s{case_idx}/a.png"
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_bytes(b"png")
                elif fault == "legacy_file":
                    write_text(root / "scripts/extra.sh", f'echo "refs-27.{case_idx:04d}/x"\n')
                elif fault == "png_count":
                    m = json.loads((root / "crates/parity/manifest.json").read_text())
                    m["screens"][0]["png_count"] += 1
                    write_json(root / "crates/parity/manifest.json", m)
                elif fault == "unmanifested_dir":
                    (root / refs_dir / f"unlisted-{case_idx}").mkdir(parents=True)
                elif fault == "positioned_plus_one":
                    p = root / f"assets/icons/px/extra@32x32/ffffffff@{case_idx}_1.png"
                    p.parent.mkdir(parents=True, exist_ok=True)
                    p.write_bytes(b"png")
                errors, _ = gate.check_repo(root)
                if fault == "none":
                    self.assertEqual(errors, [], f"case {case_idx}: {errors}")
                else:
                    self.assertTrue(errors, f"case {case_idx} fault={fault} was not rejected")


if __name__ == "__main__":
    unittest.main()
