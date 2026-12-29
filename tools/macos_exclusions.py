#!/usr/bin/env python3
from dataclasses import dataclass
import json
from pathlib import Path
import re
from typing import Any

ROOT = Path(__file__).resolve().parent.parent
MANIFEST_RELPATH = Path("crates/app/tests/common/macos_exclusions.json")
SCHEMA_VERSION = 1
VALID_KINDS = ("guarded_test", "flow", "other_test")
TOP_KEYS = frozenset(("schema_version", "exclusions"))
ENTRY_KEYS = frozenset(("kind", "id", "issue", "owner", "reason"))
ISSUE_RE = re.compile(r"^#\d+$")
FLOW_RE = re.compile(r"^[a-z0-9_]+$")


@dataclass(frozen=True)
class Exclusion:
    kind: str
    id: str
    issue: str
    owner: str
    reason: str

    def detail(self) -> str:
        return f" ({self.issue}, owner={self.owner}: {self.reason})"


def _require_nonempty_str(value: Any, field: str, index: int) -> str:
    if not isinstance(value, str):
        raise ValueError(f"exclusion {index} field {field!r} must be a string")
    if not value or value.strip() != value:
        raise ValueError(f"exclusion {index} field {field!r} must be non-empty without outer whitespace")
    return value


def parse_manifest(data: Any) -> list[Exclusion]:
    if not isinstance(data, dict):
        raise ValueError("exclusion manifest must be a JSON object")
    keys = frozenset(data.keys())
    if keys != TOP_KEYS:
        raise ValueError(f"exclusion manifest keys must be {sorted(TOP_KEYS)}, got {sorted(keys)}")
    version = data["schema_version"]
    if type(version) is not int or version != SCHEMA_VERSION:
        raise ValueError(f"exclusion manifest schema_version must be {SCHEMA_VERSION}, got {version!r}")
    raw_entries = data["exclusions"]
    if not isinstance(raw_entries, list):
        raise ValueError("exclusion manifest 'exclusions' must be a list")
    entries: list[Exclusion] = []
    seen_pairs: set[tuple[str, str]] = set()
    seen_tests: dict[str, str] = {}
    for index, raw in enumerate(raw_entries):
        if not isinstance(raw, dict):
            raise ValueError(f"exclusion {index} must be an object")
        entry_keys = frozenset(raw.keys())
        if entry_keys != ENTRY_KEYS:
            raise ValueError(
                f"exclusion {index} keys must be {sorted(ENTRY_KEYS)}, got {sorted(entry_keys)}"
            )
        kind = _require_nonempty_str(raw["kind"], "kind", index)
        if kind not in VALID_KINDS:
            raise ValueError(f"exclusion {index} has unknown kind {kind!r}")
        entry_id = _require_nonempty_str(raw["id"], "id", index)
        issue = _require_nonempty_str(raw["issue"], "issue", index)
        if not ISSUE_RE.match(issue):
            raise ValueError(f"exclusion {index} issue {issue!r} must match #N")
        owner = _require_nonempty_str(raw["owner"], "owner", index)
        reason = _require_nonempty_str(raw["reason"], "reason", index)
        if kind == "flow":
            if not FLOW_RE.match(entry_id):
                raise ValueError(f"exclusion {index} flow id {entry_id!r} must match [a-z0-9_]+")
        else:
            target, sep, test_name = entry_id.partition("::")
            if not sep or not target or not test_name:
                raise ValueError(f"exclusion {index} test id {entry_id!r} must be target::test")
            previous_kind = seen_tests.get(entry_id)
            if previous_kind is not None and previous_kind != kind:
                raise ValueError(f"test id {entry_id!r} appears in both {previous_kind} and {kind}")
            seen_tests[entry_id] = kind
        pair = (kind, entry_id)
        if pair in seen_pairs:
            raise ValueError(f"duplicate exclusion {kind}:{entry_id}")
        seen_pairs.add(pair)
        entries.append(Exclusion(kind=kind, id=entry_id, issue=issue, owner=owner, reason=reason))
    return entries


def manifest_path(root: Path) -> Path:
    return Path(root) / MANIFEST_RELPATH


def load_manifest(root: Path = ROOT) -> list[Exclusion]:
    path = manifest_path(root)
    return parse_manifest(json.loads(path.read_text(encoding="utf-8")))


def exclusions_by_kind(root: Path, kind: str) -> dict[str, Exclusion]:
    if kind not in VALID_KINDS:
        raise ValueError(f"unknown exclusion kind {kind!r}")
    return {entry.id: entry for entry in load_manifest(root) if entry.kind == kind}


def validate_against_inventory(
    entries: list[Exclusion],
    guarded_ids: set[str],
    flow_ids: set[str],
    other_ids: set[str],
) -> list[str]:
    errors: list[str] = []
    buckets = {
        "guarded_test": guarded_ids,
        "flow": flow_ids,
        "other_test": other_ids,
    }
    overlap = guarded_ids & other_ids
    if overlap:
        for test_id in sorted(overlap):
            errors.append(f"inventory overlap between guarded_test and other_test: {test_id}")
    for entry in entries:
        if entry.id not in buckets[entry.kind]:
            errors.append(f"{entry.kind}:{entry.id}: not in discovered macOS inventory")
        if entry.kind == "flow" and "checked" not in entry.reason:
            errors.append(f"flow:{entry.id}: reason must state where it is checked")
    return errors
