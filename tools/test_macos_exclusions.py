import copy
import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import macos_exclusions as me
import macos_guarded_tests as mg
import macos_other_tests as mo


def sample_entry(kind="other_test", entry_id="demo::case", issue="#1805", owner="macos-hosted-ci", reason="checked on macOS"):
    return {
        "kind": kind,
        "id": entry_id,
        "issue": issue,
        "owner": owner,
        "reason": reason,
    }


class ManifestContract(unittest.TestCase):
    def test_live_manifest_matches_discovered_inventory_and_has_no_inline_dicts(self):
        entries = me.load_manifest(me.ROOT)
        self.assertEqual(len(entries), 72)
        _, _, guarded_tests = mg.discover(mg.ROOT)
        guarded_ids = {f"{t['target']}::{t['name']}" for t in guarded_tests if t["mac_applicable"]}
        flow_ids = set(mg.flow_names(mg.ROOT))
        _, _, other_tests = mo.discover(mo.ROOT)
        other_ids = {f"{t['target']}::{t['name']}" for t in other_tests if t["mac_applicable"]}
        self.assertEqual(me.validate_against_inventory(entries, guarded_ids, flow_ids, other_ids), [])
        self.assertEqual(len(mg.excluded_tests(mg.ROOT)), 1)
        self.assertEqual(len(mg.excluded_flows(mg.ROOT)), 11)
        self.assertEqual(len(mo.excluded_other_tests(mo.ROOT)), 60)
        self.assertFalse(hasattr(mg, "EXCLUDED_TESTS"))
        self.assertFalse(hasattr(mg, "EXCLUDED_FLOWS"))
        self.assertFalse(hasattr(mo, "EXCLUDED_OTHER_TESTS"))
        for entry in entries:
            if entry.issue == "#1644":
                self.assertEqual(entry.owner, "replay-adapters")

    def test_bounded_validation_rejects_every_missing_or_blank_required_field(self):
        base = {"schema_version": 1, "exclusions": [sample_entry()]}
        self.assertEqual(len(me.parse_manifest(base)), 1)
        for field in sorted(me.ENTRY_KEYS):
            with self.subTest(missing=field):
                doc = copy.deepcopy(base)
                del doc["exclusions"][0][field]
                with self.assertRaises(ValueError):
                    me.parse_manifest(doc)
            for bad in ("", "   ", f" {sample_entry()[field]}", 123, None):
                with self.subTest(field=field, bad=bad):
                    doc = copy.deepcopy(base)
                    doc["exclusions"][0][field] = bad
                    with self.assertRaises(ValueError):
                        me.parse_manifest(doc)
        extra = copy.deepcopy(base)
        extra["exclusions"][0]["extra"] = "unexpected"
        with self.assertRaises(ValueError):
            me.parse_manifest(extra)

    def test_bounded_validation_rejects_bad_schema_versions_and_ids(self):
        for bad_version in (0, 2, True, "1", None):
            with self.subTest(version=bad_version):
                with self.assertRaises(ValueError):
                    me.parse_manifest({"schema_version": bad_version, "exclusions": []})
        for bad_issue in ("1805", "#abc", "#", "#12a"):
            with self.subTest(issue=bad_issue):
                with self.assertRaises(ValueError):
                    me.parse_manifest({"schema_version": 1, "exclusions": [sample_entry(issue=bad_issue)]})
        for kind, bad_id in (
            ("guarded_test", "no_separator"),
            ("guarded_test", "target::"),
            ("guarded_test", "::name"),
            ("other_test", "missing_colon"),
            ("flow", "Bad-Name"),
            ("flow", "target::test"),
            ("unknown", "demo::a"),
        ):
            with self.subTest(kind=kind, id=bad_id):
                with self.assertRaises(ValueError):
                    me.parse_manifest({"schema_version": 1, "exclusions": [sample_entry(kind=kind, entry_id=bad_id)]})

    def test_bounded_validation_checks_every_kind_pair_for_duplicates_and_collisions(self):
        for first_kind in me.VALID_KINDS:
            for second_kind in me.VALID_KINDS:
                same_id = "shared_flow" if first_kind == "flow" and second_kind == "flow" else "demo::same"
                if (first_kind == "flow") != (second_kind == "flow"):
                    continue
                with self.subTest(first=first_kind, second=second_kind):
                    doc = {
                        "schema_version": 1,
                        "exclusions": [
                            sample_entry(kind=first_kind, entry_id=same_id),
                            sample_entry(kind=second_kind, entry_id=same_id),
                        ],
                    }
                    with self.assertRaises(ValueError):
                        me.parse_manifest(doc)

    def test_inventory_validation_rejects_stale_and_overlapping_entries(self):
        entries = [
            me.Exclusion("guarded_test", "g::missing", "#1", "owner", "reason"),
            me.Exclusion("flow", "parity_x", "#2", "owner", "no check location"),
            me.Exclusion("other_test", "o::missing", "#3", "owner", "reason"),
        ]
        errors = me.validate_against_inventory(entries, {"g::live", "shared::t"}, {"parity_x"}, {"o::live", "shared::t"})
        self.assertIn("inventory overlap between guarded_test and other_test: shared::t", errors)
        self.assertIn("guarded_test:g::missing: not in discovered macOS inventory", errors)
        self.assertIn("flow:parity_x: reason must state where it is checked", errors)
        self.assertIn("other_test:o::missing: not in discovered macOS inventory", errors)


class ExclusionCli(unittest.TestCase):
    def test_list_outputs_include_manifest_owners(self):
        import contextlib
        import io
        from unittest import mock

        for module, expected_marker in (
            (mg, "owner=replay-adapters"),
            (mo, "owner=macos-hosted-ci"),
        ):
            with self.subTest(module=module.__name__):
                out = io.StringIO()
                with mock.patch.object(sys, "argv", [module.__name__, "--list"]), contextlib.redirect_stdout(out):
                    rc = module.main()
                self.assertEqual(rc, 0)
                self.assertIn(expected_marker, out.getvalue())


if __name__ == "__main__":
    unittest.main()
