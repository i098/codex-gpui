from pathlib import Path
import re
import sys
import tomllib

import yaml

SKIA_CRATES = ("skia-safe", "skia-bindings")
DEP_TABLES = ("dependencies", "dev-dependencies", "build-dependencies")
VERSION_ASSIGN = re.compile(r"""^version=(?:"([^"\s]+)"|'([^'\s]+)'|([^\s#]+))(?:\s|$)""")


def read_skia_sh_version(path: Path) -> tuple[str | None, list[str]]:
    if not path.is_file():
        return None, [f"missing {path}"]
    versions = []
    for line in path.read_text().splitlines():
        match = VERSION_ASSIGN.match(line.strip())
        if match:
            versions.append(next(group for group in match.groups() if group is not None))
    if len(versions) != 1:
        return None, [f"{path} must define exactly one version= assignment, found {len(versions)}"]
    return versions[0], []


def iter_dep_entries(manifest: dict):
    workspace = manifest.get("workspace")
    if isinstance(workspace, dict) and isinstance(workspace.get("dependencies"), dict):
        yield "workspace.dependencies", workspace["dependencies"]
    for table in DEP_TABLES:
        deps = manifest.get(table)
        if isinstance(deps, dict):
            yield table, deps
    targets = manifest.get("target")
    if isinstance(targets, dict):
        for target_name, target_data in targets.items():
            if not isinstance(target_data, dict):
                continue
            for table in DEP_TABLES:
                deps = target_data.get(table)
                if isinstance(deps, dict):
                    yield f"target.{target_name}.{table}", deps


def manifest_paths(root: Path) -> list[Path]:
    paths = []
    root_manifest = root / "Cargo.toml"
    if root_manifest.is_file():
        paths.append(root_manifest)
    crates_dir = root / "crates"
    if crates_dir.is_dir():
        paths.extend(sorted(crates_dir.glob("*/Cargo.toml")))
    return paths


def check_manifests(root: Path, expected: str) -> list[str]:
    errors = []
    found_skia_safe = False
    for path in manifest_paths(root):
        rel = path.relative_to(root)
        manifest = tomllib.loads(path.read_text())
        for table_name, deps in iter_dep_entries(manifest):
            for crate in SKIA_CRATES:
                if crate not in deps:
                    continue
                if crate == "skia-safe":
                    found_skia_safe = True
                spec = deps[crate]
                if isinstance(spec, dict) and spec.get("workspace") is True:
                    continue
                version = spec if isinstance(spec, str) else spec.get("version") if isinstance(spec, dict) else None
                if not isinstance(version, str):
                    errors.append(f"{rel} [{table_name}] {crate} has no version string")
                    continue
                if version != f"={expected}":
                    errors.append(
                        f"{rel} [{table_name}] pins {crate} to {version!r}, expected '={expected}' to match tools/shapes/skia.sh"
                    )
    if not found_skia_safe:
        errors.append("no Cargo.toml declares skia-safe")
    return errors


def check_cargo_lock(root: Path, expected: str) -> list[str]:
    lock_path = root / "Cargo.lock"
    if not lock_path.is_file():
        return [f"missing {lock_path.relative_to(root)}"]
    lock = tomllib.loads(lock_path.read_text())
    packages = lock.get("package", [])
    errors = []
    found_skia_safe = False
    for pkg in packages:
        name = pkg.get("name")
        if name not in SKIA_CRATES:
            continue
        if name == "skia-safe":
            found_skia_safe = True
        version = pkg.get("version")
        if version != expected:
            errors.append(f"Cargo.lock has {name} {version!r}, expected {expected!r} to match tools/shapes/skia.sh")
    if not found_skia_safe:
        errors.append("Cargo.lock has no skia-safe package")
    return errors


def check_dependabot(root: Path) -> list[str]:
    path = root / ".github" / "dependabot.yml"
    if not path.is_file():
        return ["missing .github/dependabot.yml"]
    data = yaml.safe_load(path.read_text())
    if not isinstance(data, dict):
        return [".github/dependabot.yml must be a YAML mapping"]
    updates = data.get("updates")
    if not isinstance(updates, list):
        return [".github/dependabot.yml has no updates list"]
    cargo_entries = [
        entry
        for entry in updates
        if isinstance(entry, dict) and entry.get("package-ecosystem") == "cargo" and entry.get("directory") == "/"
    ]
    if len(cargo_entries) != 1:
        return [f".github/dependabot.yml must have exactly one root cargo entry, found {len(cargo_entries)}"]
    cargo = cargo_entries[0]
    errors = []
    groups = cargo.get("groups")
    has_wildcard_group = False
    if isinstance(groups, dict):
        for group in groups.values():
            if not isinstance(group, dict):
                continue
            applies_to = group.get("applies-to", "version-updates")
            patterns = group.get("patterns", [])
            if applies_to == "version-updates" and isinstance(patterns, list) and "*" in patterns:
                has_wildcard_group = True
    if not has_wildcard_group:
        errors.append(".github/dependabot.yml must group root cargo version-updates with pattern '*'")
    ignores = cargo.get("ignore", [])
    if not isinstance(ignores, list):
        ignores = []
    for crate in SKIA_CRATES:
        matched = any(
            isinstance(item, dict)
            and item.get("dependency-name") == crate
            and "update-types" not in item
            and "versions" not in item
            for item in ignores
        )
        if not matched:
            errors.append(
                f".github/dependabot.yml must ignore all updates for {crate!r} without update-types or versions limits"
            )
    return errors


def check_repo(root: Path) -> list[str]:
    expected, errors = read_skia_sh_version(root / "tools" / "shapes" / "skia.sh")
    if expected is not None:
        errors.extend(check_manifests(root, expected))
        errors.extend(check_cargo_lock(root, expected))
    errors.extend(check_dependabot(root))
    return errors


def main() -> int:
    root = Path(__file__).resolve().parents[2]
    errors = check_repo(root)
    if errors:
        for error in errors:
            print(error, file=sys.stderr)
        return 1
    expected, _ = read_skia_sh_version(root / "tools" / "shapes" / "skia.sh")
    print(f"skia-safe {expected} matches tools/shapes/skia.sh, Cargo.lock, and .github/dependabot.yml")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
