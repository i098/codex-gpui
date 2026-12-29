import importlib.util
from pathlib import Path
import tempfile
import unittest

import yaml

ROOT = Path(__file__).resolve().parent.parent
SPEC = importlib.util.spec_from_file_location(
    "check_skia_version", ROOT / "tools" / "shapes" / "check_skia_version.py"
)
checker = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(checker)


def write_repo(
    root: Path,
    skia_sh: str = "version=0.153.3 remote=/tmp/cgx-mac/skia-build\n",
    shapes_cargo: str = (
        '[package]\nname = "shapes"\n'
        '[target.\'cfg(target_os = "macos")\'.dependencies]\n'
        'skia-safe = { version = "=0.153.3", default-features = false, features = ["binary-cache"] }\n'
    ),
    cargo_lock: str = (
        '[[package]]\nname = "skia-bindings"\nversion = "0.153.3"\n'
        '[[package]]\nname = "skia-safe"\nversion = "0.153.3"\n'
    ),
    dependabot: dict | None = None,
) -> None:
    if dependabot is None:
        dependabot = {
            "version": 2,
            "updates": [
                {
                    "package-ecosystem": "cargo",
                    "directory": "/",
                    "schedule": {"interval": "weekly"},
                    "groups": {
                        "cargo-dependencies": {
                            "applies-to": "version-updates",
                            "patterns": ["*"],
                        }
                    },
                    "ignore": [
                        {"dependency-name": "skia-safe"},
                        {"dependency-name": "skia-bindings"},
                    ],
                }
            ],
        }
    (root / "tools" / "shapes").mkdir(parents=True, exist_ok=True)
    (root / "crates" / "shapes").mkdir(parents=True, exist_ok=True)
    (root / ".github").mkdir(parents=True, exist_ok=True)
    (root / "tools" / "shapes" / "skia.sh").write_text(skia_sh)
    (root / "crates" / "shapes" / "Cargo.toml").write_text(shapes_cargo)
    (root / "Cargo.lock").write_text(cargo_lock)
    (root / ".github" / "dependabot.yml").write_text(yaml.safe_dump(dependabot))


class SkiaVersionAndDependabotTest(unittest.TestCase):
    def test_repository_matches_skia_sh_and_groups_dependabot(self):
        self.assertEqual(checker.check_repo(ROOT), [])

    def test_repository_keeps_accesskit_ignore(self):
        config = yaml.safe_load((ROOT / ".github" / "dependabot.yml").read_text())
        cargo = next(item for item in config["updates"] if item["package-ecosystem"] == "cargo")
        self.assertIn(
            {
                "dependency-name": "accesskit*",
                "update-types": ["version-update:semver-major", "version-update:semver-minor"],
            },
            cargo["ignore"],
        )

    def test_bounded_formats_and_mismatch_matrix(self):
        sh_forms = [
            "version=0.153.3 remote=/tmp/cgx-mac/skia-build\n",
            'version="0.153.3" remote=/tmp/cgx-mac/skia-build\n',
            "version='0.153.3' remote=/tmp/cgx-mac/skia-build\n",
        ]
        cargo_forms = [
            ('dependencies', 'skia-safe = "={ver}"'),
            ('dev-dependencies', 'skia-safe = {{ version = "={ver}", default-features = false }}'),
            ('target.\'cfg(target_os = "macos")\'.dependencies', 'skia-safe = {{ version = "={ver}" }}'),
        ]
        for sh_line in sh_forms:
            for section, line_template in cargo_forms:
                for ver, expected_ok in (("0.153.3", True), ("0.159.0", False)):
                    with self.subTest(sh=sh_line.strip(), section=section, ver=ver):
                        with tempfile.TemporaryDirectory() as tmp:
                            root = Path(tmp)
                            cargo_text = f'[package]\nname = "shapes"\n[{section}]\n{line_template.format(ver=ver)}\n'
                            write_repo(root, skia_sh=sh_line, shapes_cargo=cargo_text)
                            errors = checker.check_repo(root)
                            self.assertEqual(errors == [], expected_ok, errors)

    def test_rejects_unpinned_or_non_exact_range(self):
        for bad_spec in ('"0.153.3"', '"^0.153.3"', '">=0.153.3"'):
            with self.subTest(spec=bad_spec):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    write_repo(
                        root,
                        shapes_cargo=f'[package]\nname = "shapes"\n[dependencies]\nskia-safe = {bad_spec}\n',
                    )
                    self.assertTrue(any("expected '=0.153.3'" in err for err in checker.check_repo(root)))

    def test_rejects_other_crate_and_lockfile_drift(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_repo(root)
            (root / "crates" / "other").mkdir(parents=True)
            (root / "crates" / "other" / "Cargo.toml").write_text(
                '[package]\nname = "other"\n[dependencies]\nskia-bindings = "=0.159.0"\n'
            )
            errors = checker.check_repo(root)
            self.assertTrue(any("crates/other/Cargo.toml" in err and "skia-bindings" in err for err in errors))

        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            write_repo(
                root,
                cargo_lock=(
                    '[[package]]\nname = "skia-bindings"\nversion = "0.153.3"\n'
                    '[[package]]\nname = "skia-safe"\nversion = "0.153.3"\n'
                    '[[package]]\nname = "skia-safe"\nversion = "0.159.0"\n'
                ),
            )
            errors = checker.check_repo(root)
            self.assertTrue(any("Cargo.lock" in err and "0.159.0" in err for err in errors))

    def test_rejects_missing_or_duplicate_skia_sh_version(self):
        for text, expected in (("", "found 0"), ("version=0.153.3\nversion=0.159.0\n", "found 2")):
            with self.subTest(text=text):
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    write_repo(root, skia_sh=text)
                    errors = checker.check_repo(root)
                    self.assertTrue(any(expected in err for err in errors), errors)

    def test_rejects_dependabot_missing_group_or_skia_ignore(self):
        base = {
            "version": 2,
            "updates": [
                {
                    "package-ecosystem": "cargo",
                    "directory": "/",
                    "schedule": {"interval": "weekly"},
                    "groups": {"cargo-dependencies": {"applies-to": "version-updates", "patterns": ["*"]}},
                    "ignore": [
                        {"dependency-name": "skia-safe"},
                        {"dependency-name": "skia-bindings"},
                    ],
                }
            ],
        }
        mutations = [
            lambda d: d["updates"][0].pop("groups"),
            lambda d: d["updates"][0]["groups"]["cargo-dependencies"].__setitem__("applies-to", "security-updates"),
            lambda d: d["updates"][0]["ignore"].pop(0),
            lambda d: d["updates"][0]["ignore"].pop(1),
            lambda d: d["updates"][0]["ignore"][0].__setitem__("update-types", ["version-update:semver-major"]),
            lambda d: d["updates"][0]["ignore"][0].__setitem__("versions", ["0.159.0"]),
        ]
        for index, mutate in enumerate(mutations):
            with self.subTest(mutation=index):
                config = yaml.safe_load(yaml.safe_dump(base))
                mutate(config)
                with tempfile.TemporaryDirectory() as tmp:
                    root = Path(tmp)
                    write_repo(root, dependabot=config)
                    self.assertTrue(checker.check_repo(root))


if __name__ == "__main__":
    unittest.main()
