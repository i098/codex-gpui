import json
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
MANIFEST_PATH = pathlib.Path("crates/parity/manifest.json")
ALLOWLIST_PATH = pathlib.Path("tools/ref_versions_allowlist.json")
CHECK_JSON_PATH = pathlib.Path("tools/icons/check.json")
SCAN_ROOTS = (".github", "crates", "scripts", "tools")
SELF_PATHS = frozenset({
    "tools/check_ref_versions.py",
    "tools/test_ref_versions.py",
    "tools/ref_versions_allowlist.json",
})
SKIP_SUFFIXES = frozenset({
    ".md",
    ".png",
    ".jpg",
    ".jpeg",
    ".webp",
    ".woff2",
    ".ttf",
    ".ico",
    ".wasm",
    ".a",
})
APP_VERSION_RE = re.compile(r"^\d+\.\d+$")
LEGACY_REF_RE = re.compile(r"\brefs-\d+\.\d+\b")
PNG_VARIANT_RE = re.compile(r"^([a-z0-9-]+)@(\d+x\d+)\.png$")
POSITIONED_ICON_RE = re.compile(r"@\d+_\d+\.png$")
PATCH_CODE_RE = re.compile(r"icons/px/patch-|\bpaint_patches\b")


def load_json(path):
    return json.loads(path.read_text(encoding="utf-8"))


def check_manifest(root):
    errors = []
    manifest_file = root / MANIFEST_PATH
    if not manifest_file.is_file():
        return None, [f"missing manifest: {MANIFEST_PATH}"]
    manifest = load_json(manifest_file)
    if type(manifest.get("schema_version")) is not int or manifest["schema_version"] != 1:
        errors.append(f"{MANIFEST_PATH}: schema_version must be integer 1")
    app_version = manifest.get("app_version")
    if not isinstance(app_version, str) or not APP_VERSION_RE.match(app_version):
        errors.append(f"{MANIFEST_PATH}: app_version must match N.N, got {app_version!r}")
    refs_dir_value = manifest.get("refs_dir")
    if (
        not isinstance(refs_dir_value, str)
        or not refs_dir_value
        or pathlib.PurePosixPath(refs_dir_value).is_absolute()
        or ".." in pathlib.PurePosixPath(refs_dir_value).parts
    ):
        errors.append(f"{MANIFEST_PATH}: refs_dir must be a safe relative path, got {refs_dir_value!r}")
        return None, errors
    refs_dir = root / refs_dir_value
    if not refs_dir.is_dir():
        errors.append(f"{MANIFEST_PATH}: refs_dir {refs_dir_value!r} does not exist")
        return None, errors
    screens = manifest.get("screens")
    if not isinstance(screens, list) or not screens:
        errors.append(f"{MANIFEST_PATH}: screens must be a non-empty list")
        return manifest, errors
    seen = set()
    for entry in screens:
        name = entry.get("name")
        if not isinstance(name, str) or not name or "/" in name or name in (".", ".."):
            errors.append(f"{MANIFEST_PATH}: invalid screen name {name!r}")
            continue
        if name in seen:
            errors.append(f"{MANIFEST_PATH}: duplicate screen name {name!r}")
            continue
        seen.add(name)
        if entry.get("status") not in ("wired", "unwired"):
            errors.append(f"{MANIFEST_PATH}: screen {name!r} has invalid status {entry.get('status')!r}")
        screen_dir = refs_dir / name
        if not screen_dir.is_dir():
            errors.append(f"{MANIFEST_PATH}: missing screen directory {refs_dir_value}/{name}")
            continue
        pngs = sorted(p.name for p in screen_dir.glob("*.png"))
        themes = set()
        sizes = set()
        for filename in pngs:
            match = PNG_VARIANT_RE.match(filename)
            if not match:
                errors.append(f"{refs_dir_value}/{name}/{filename}: unexpected PNG filename")
                continue
            themes.add(match.group(1))
            sizes.add(match.group(2))
        if entry.get("png_count") != len(pngs):
            errors.append(
                f"{MANIFEST_PATH}: screen {name!r} png_count is {entry.get('png_count')}, disk has {len(pngs)}"
            )
        expected_themes = sorted(themes)
        if sorted(entry.get("themes", [])) != expected_themes:
            errors.append(
                f"{MANIFEST_PATH}: screen {name!r} themes {entry.get('themes')} != {expected_themes}"
            )
        expected_sizes = sorted(sizes)
        if sorted(entry.get("sizes", [])) != expected_sizes:
            errors.append(
                f"{MANIFEST_PATH}: screen {name!r} sizes {entry.get('sizes')} != {expected_sizes}"
            )
    return manifest, errors


def check_allowlist(root, manifest):
    errors = []
    allowlist_file = root / ALLOWLIST_PATH
    if not allowlist_file.is_file():
        return None, [f"missing allowlist: {ALLOWLIST_PATH}"]
    allowlist = load_json(allowlist_file)
    non_screen = allowlist.get("non_screen_ref_dirs")
    if not isinstance(non_screen, list) or not all(isinstance(d, str) and d for d in non_screen):
        errors.append(f"{ALLOWLIST_PATH}: non_screen_ref_dirs must be a list of strings")
        non_screen = []
    if len(non_screen) != len(set(non_screen)):
        errors.append(f"{ALLOWLIST_PATH}: duplicate entry in non_screen_ref_dirs")
    max_positioned = allowlist.get("max_positioned_icon_files")
    if type(max_positioned) is not int or max_positioned < 0:
        errors.append(f"{ALLOWLIST_PATH}: max_positioned_icon_files must be a non-negative integer")
    readers = allowlist.get("legacy_ref_readers")
    if not isinstance(readers, list):
        errors.append(f"{ALLOWLIST_PATH}: legacy_ref_readers must be a list")
        readers = []
    seen_paths = set()
    for item in readers:
        path = item.get("path")
        ref_dir = item.get("ref_dir")
        count = item.get("count")
        reason = item.get("reason")
        if not isinstance(path, str) or not path or path in seen_paths:
            errors.append(f"{ALLOWLIST_PATH}: invalid or duplicate legacy reader path {path!r}")
            continue
        seen_paths.add(path)
        if not isinstance(ref_dir, str) or not LEGACY_REF_RE.fullmatch(ref_dir):
            errors.append(f"{ALLOWLIST_PATH}: invalid ref_dir {ref_dir!r} for {path}")
        if type(count) is not int or count <= 0:
            errors.append(f"{ALLOWLIST_PATH}: count must be positive integer for {path}")
        if not isinstance(reason, str) or not reason.strip():
            errors.append(f"{ALLOWLIST_PATH}: missing reason for {path}")
        if not (root / path).is_file():
            errors.append(f"{ALLOWLIST_PATH}: allowlisted file does not exist: {path}")
    if manifest and isinstance(manifest.get("refs_dir"), str):
        refs_dir = root / manifest["refs_dir"]
        if refs_dir.is_dir():
            manifest_names = {s["name"] for s in manifest.get("screens", []) if isinstance(s.get("name"), str)}
            allowed_non_screen = set(non_screen)
            actual_dirs = {p.name for p in refs_dir.iterdir() if p.is_dir()}
            unknown = sorted(actual_dirs - manifest_names - allowed_non_screen)
            if unknown:
                errors.append(f"{manifest['refs_dir']}/ has unmanifested directories: {unknown}")
            missing_non_screen = sorted(allowed_non_screen - actual_dirs)
            if missing_non_screen:
                errors.append(
                    f"{ALLOWLIST_PATH}: non_screen_ref_dirs not found under {manifest['refs_dir']}/: {missing_non_screen}"
                )
    return allowlist, errors


def check_patch_crops(root):
    errors = []
    assets_dir = root / "assets"
    if assets_dir.is_dir():
        for path in sorted(assets_dir.rglob("patch-*")):
            errors.append(f"forbidden patch crop asset: {path.relative_to(root).as_posix()}")
    crates_dir = root / "crates"
    if crates_dir.is_dir():
        for path in sorted(crates_dir.rglob("*.rs")):
            rel = path.relative_to(root).as_posix()
            text = path.read_text(encoding="utf-8")
            match = PATCH_CODE_RE.search(text)
            if match:
                errors.append(f"forbidden patch crop loader reference {match.group(0)!r} in {rel}")
    return errors


def check_positioned_icons(root, allowlist):
    errors = []
    max_allowed = allowlist.get("max_positioned_icon_files")
    if type(max_allowed) is not int or max_allowed < 0:
        return errors, 0
    px_dir = root / "assets/icons/px"
    count = 0
    if px_dir.is_dir():
        count = sum(1 for p in px_dir.rglob("*.png") if POSITIONED_ICON_RE.search(p.name))
    if count > max_allowed:
        errors.append(
            f"assets/icons/px has {count} positioned @x_y.png files, exceeding allowlist limit {max_allowed}"
        )
    return errors, count


def check_legacy_readers(root, allowlist):
    errors = []
    by_path = {
        item["path"]: item
        for item in allowlist.get("legacy_ref_readers", [])
        if isinstance(item.get("path"), str)
    }
    found = {}
    for root_name in SCAN_ROOTS:
        scan_dir = root / root_name
        if not scan_dir.is_dir():
            continue
        for path in sorted(scan_dir.rglob("*")):
            if not path.is_file() or path.suffix.lower() in SKIP_SUFFIXES:
                continue
            rel = path.relative_to(root).as_posix()
            if rel in SELF_PATHS:
                continue
            try:
                text = path.read_text(encoding="utf-8")
            except UnicodeDecodeError:
                continue
            hits = LEGACY_REF_RE.findall(text)
            if hits:
                found[rel] = hits
    for rel, hits in sorted(found.items()):
        entry = by_path.get(rel)
        if entry is None:
            errors.append(f"unexpected legacy ref reference {sorted(set(hits))} in {rel}")
            continue
        unexpected_dirs = sorted(set(hits) - {entry["ref_dir"]})
        if unexpected_dirs:
            errors.append(f"{rel} references unexpected legacy dirs {unexpected_dirs}, allowed {entry['ref_dir']!r}")
        if len(hits) != entry["count"]:
            errors.append(
                f"{rel} has {len(hits)} legacy ref references, allowlist expects {entry['count']}"
            )
    for rel in sorted(set(by_path) - set(found)):
        errors.append(f"stale legacy allowlist entry (no remaining references): {rel}")
    return errors


def check_icon_cases(root, manifest, allowlist):
    errors = []
    check_file = root / CHECK_JSON_PATH
    if not check_file.is_file():
        return [f"missing icon check file: {CHECK_JSON_PATH}"]
    cases = load_json(check_file)
    if not isinstance(cases, list) or not cases:
        return [f"{CHECK_JSON_PATH}: must be a non-empty JSON list"]
    refs_prefix = manifest["refs_dir"]
    allowed_prefixes = {refs_prefix}
    for item in allowlist.get("legacy_ref_readers", []):
        if item.get("path") == CHECK_JSON_PATH.as_posix() and isinstance(item.get("ref_dir"), str):
            allowed_prefixes.add(item["ref_dir"])
    for index, case in enumerate(cases):
        ref = case.get("ref")
        if not isinstance(ref, str) or "/" not in ref:
            errors.append(f"{CHECK_JSON_PATH}[{index}]: invalid ref {ref!r}")
            continue
        prefix, rest = ref.split("/", 1)
        if prefix not in allowed_prefixes:
            errors.append(f"{CHECK_JSON_PATH}[{index}]: ref prefix {prefix!r} not in {sorted(allowed_prefixes)}")
            continue
        target = root / prefix / rest
        if not target.is_file():
            errors.append(f"{CHECK_JSON_PATH}[{index}]: missing target {prefix}/{rest}")
    return errors


def check_repo(root=ROOT):
    root = pathlib.Path(root)
    manifest, errors = check_manifest(root)
    allowlist, allowlist_errors = check_allowlist(root, manifest)
    errors.extend(allowlist_errors)
    errors.extend(check_patch_crops(root))
    if allowlist is not None:
        pos_errors, positioned_count = check_positioned_icons(root, allowlist)
        errors.extend(pos_errors)
        errors.extend(check_legacy_readers(root, allowlist))
    else:
        positioned_count = 0
    if manifest is not None and allowlist is not None and isinstance(manifest.get("refs_dir"), str):
        errors.extend(check_icon_cases(root, manifest, allowlist))
    summary = {
        "app_version": manifest.get("app_version") if manifest else None,
        "refs_dir": manifest.get("refs_dir") if manifest else None,
        "screens": len(manifest.get("screens", [])) if manifest else 0,
        "positioned_icons": positioned_count,
        "legacy_readers": len(allowlist.get("legacy_ref_readers", [])) if allowlist else 0,
    }
    return errors, summary


def main():
    errors, summary = check_repo(ROOT)
    if errors:
        for error in errors:
            print(f"ref-version gate: {error}", file=sys.stderr)
        return 1
    print(
        f"ref-version gate ok: app_version={summary['app_version']} "
        f"refs_dir={summary['refs_dir']} screens={summary['screens']} "
        f"legacy_readers={summary['legacy_readers']} "
        f"positioned_icons={summary['positioned_icons']}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
