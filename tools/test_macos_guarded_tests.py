import contextlib
import io
import os
import stat
import sys
import tempfile
import unittest
from pathlib import Path
from unittest import mock

sys.path.insert(0, str(Path(__file__).resolve().parent))
import macos_guarded_tests as mg


def cargo_output(statuses, passed, failed, ignored):
    lines = ["running 0 tests"]
    for name, status in statuses.items():
        lines.append(f"test {name} ... {status}")
    lines.append(
        f"test result: {'ok' if failed == 0 else 'FAILED'}. "
        f"{passed} passed; {failed} failed; {ignored} ignored; 0 measured; 0 filtered out; finished in 0.01s"
    )
    return "\n".join(lines) + "\n"


class Inventory(unittest.TestCase):
    def test_lists_the_macos_guarded_tests_at_the_repo_head(self):
        files_objs, targets_objs, tests_objs = mg.discover(mg.ROOT)
        self.assertEqual(len(files_objs), len(targets_objs))
        self.assertEqual(len(targets_objs), 34)
        self.assertIn("tab_menu", targets_objs)
        guarded_names = {f"{t['target']}::{t['name']}" for t in tests_objs if t["guarded"]}
        self.assertIn("tab_menu::tab_menu_closes_tabs_to_the_right_and_the_others", guarded_names)
        self.assertIn("replay::recordings", guarded_names)
        self.assertIn("proof_matrix::capture_cell", guarded_names)
        self.assertNotIn("computer_use_settings::unsupported_sound_write_never_claims_success", guarded_names)
        occurrences, file_count = mg.guard_counts(mg.ROOT)
        self.assertEqual((occurrences, file_count), (59, 35))


class Verification(unittest.TestCase):
    def test_passes_when_every_listed_test_reports_ok(self):
        output = cargo_output({"a": "ok", "b": "ok"}, 2, 0, 0)
        self.assertEqual(mg.verify_target("demo", output, ["a", "b"], set()), [])

    def test_fails_when_a_listed_test_did_not_run(self):
        output = cargo_output({"a": "ok"}, 1, 0, 0)
        errors = mg.verify_target("demo", output, ["a", "b"], set())
        self.assertIn("demo::b: did not run", errors)

    def test_fails_when_a_listed_test_is_ignored_or_failed(self):
        output = cargo_output({"a": "ignored", "b": "FAILED"}, 0, 1, 1)
        errors = mg.verify_target("demo", output, ["a", "b"], set())
        self.assertIn("demo::a: ignored", errors)
        self.assertIn("demo::b: FAILED", errors)
        self.assertIn("demo: expected 2 passed, got 0", errors)
        self.assertIn("demo: 1 failed", errors)

    def test_fails_when_a_panicking_test_stops_the_target_process(self):
        output = "test a ... ok\ntest b ... panicked at demo.rs:1:1:\n"
        errors = mg.verify_target("demo", output, ["a", "b"], set())
        self.assertIn("demo::b: panicked", errors)

    def test_fails_when_cargo_reports_zero_tests(self):
        output = cargo_output({}, 0, 0, 0)
        errors = mg.verify_target("demo", output, ["a"], set())
        self.assertIn("demo::a: did not run", errors)
        self.assertIn("demo: expected 1 passed, got 0", errors)

    def test_fails_when_cargo_prints_no_summary(self):
        errors = mg.verify_target("demo", "test a ... ok\n", ["a"], set())
        self.assertIn("demo: no cargo test result summary", errors)

    def test_tracked_skip_must_be_listed_and_not_run(self):
        output = cargo_output({"a": "ok"}, 1, 0, 0)
        self.assertEqual(mg.verify_target("demo", output, ["a", "b"], {"demo::b"}), [])
        ran = cargo_output({"a": "ok", "b": "ok"}, 2, 0, 0)
        errors = mg.verify_target("demo", ran, ["a", "b"], {"demo::b"})
        self.assertIn("demo::b: excluded but reported ok", errors)

    def test_flows_fail_when_harness_skips_off_macos(self):
        output = "flows: macOS only, skipped\n"
        errors = mg.verify_flows(output, ["launch_home", "parity_home"], [])
        self.assertIn("flows: no flow result summary", errors)
        self.assertIn("flows::launch_home: did not run", errors)

    def test_flows_pass_when_every_flow_and_summary_match(self):
        output = "PASS launch_home (1.0 s) \nEXCLUDED parity_home\n1 flows, 1 passed, 0 failed\n"
        errors = mg.verify_flows(output, ["launch_home", "parity_home"], ["parity_home"])
        self.assertEqual(errors, [])

    def test_flows_fail_when_a_listed_flow_did_not_run(self):
        output = "PASS launch_home (1.0 s) \n1 flows, 1 passed, 0 failed\n"
        errors = mg.verify_flows(output, ["launch_home", "parity_home"], [])
        self.assertIn("flows::parity_home: did not run", errors)
        self.assertIn("flows: expected 2 passed, got 1 of 1", errors)

    def test_named_exclusions_have_a_reason_and_an_issue(self):
        for key, (issue, reason) in mg.EXCLUDED_TESTS.items():
            self.assertRegex(issue, r"^#\d+$", key)
            self.assertTrue(reason, key)
        for name, (issue, reason) in mg.EXCLUDED_FLOWS.items():
            self.assertRegex(issue, r"^#\d+$", name)
            self.assertTrue(reason, name)
        self.assertEqual(
            set(mg.EXCLUDED_TESTS),
            {
                "replay::recordings",
                "pull_requests::original_cursor_page_preserves_the_existing_rows",
                "s021::slash_menu_keyboard_replay",
                "s024::recorded_escape_permissions_and_tab_order",
                "s027::diff_selection_and_context_actions_replay",
                "s035::suggestion_hover_matches_original",
                "settings_actions::a_failed_instruction_save_keeps_the_draft_for_retry",
                "settings_actions::an_override_notice_keeps_the_personal_document_editable",
                "s016::header_interactions_match_the_original",
                "s023::stop_interrupts_only_the_active_turn",
                "settings_actions::deleting_memory_requires_confirmation_and_cancel_sends_no_reset",
                "settings_actions::enabling_memory_updates_the_persisted_state_and_the_switch",
                "settings_actions::instruction_load_failure_can_retry_without_losing_the_page",
                "settings_actions::instructions_save_cancel_and_navigation_guard_preserve_the_document",
                "settings_actions::source_and_preview_keep_the_same_unsaved_instructions",
                "settings_actions::the_instructions_grip_resizes_the_field_down_to_its_minimum",
                "settings_actions::resizing_instructions_keeps_the_document_and_scrolls_within_the_field",
                "settings_actions::retrying_a_failed_writing_disable_does_not_reenable_a_saved_change",
                "settings_actions::writing_setup_opens_the_sample_draft_without_starting_a_turn",
                "settings_actions::writing_setup_preserves_an_existing_instruction_draft",
                "settings_actions::quit_from_a_clean_window_protects_another_windows_draft",
            },
        )
        self.assertEqual(
            set(mg.EXCLUDED_FLOWS),
            {
                "parity_screenshot",
                "parity_settings",
                "parity_diff",
                "parity_terminal",
                "parity_sidebar",
                "parity_home",
                "parity_composer",
                "parity_thread",
                "parity_automations",
                "parity_mobile",
                "rail_thread_family",
                "mobile_focus_ring",
                "mobile_resize_three_widths",
                "background_terminal_tab",
                "scroll_sidebar_extent",
            },
        )

    def test_expected_tests_rejects_unknown_skip(self):
        tests = [{"target": "demo", "name": "a", "ignored": False, "guarded": True, "mac_applicable": True}]
        with self.assertRaises(ValueError):
            mg.expected_tests(tests, ["demo::missing"])


class EndToEnd(unittest.TestCase):
    def make_root(self, base):
        root = Path(base)
        tests = root / "crates" / "app" / "tests"
        tests.mkdir(parents=True)
        (tests / "demo.rs").write_text(
            '#[test]\nfn a() { if !cfg!(target_os = "macos") { return; } }\n'
            '#[test]\nfn b() { if !cfg!(target_os = "macos") { return; } }\n'
        )
        (tests / "flows.rs").write_text(
            'const FLOWS: &[(&str, Flow)] = &[\n    ("launch", f),\n];\nfn main() { if !cfg!(target_os = "macos") { return; } }\n'
        )
        return root

    def fake_cargo(self, base, body):
        bin_dir = Path(base) / "bin"
        bin_dir.mkdir()
        cargo = bin_dir / "cargo"
        cargo.write_text("#!/bin/sh\n" + body)
        cargo.chmod(cargo.stat().st_mode | stat.S_IXUSR)
        return bin_dir

    def test_run_suite_fails_when_a_listed_test_is_missing_from_cargo(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *--test\\ flows*) echo "PASS launch (0.0 s) "; echo "1 flows, 1 passed, 0 failed" ;;\n'
                '  *) echo "test a ... ok"; echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mg.run_suite(root, [], "", 5, None)
            self.assertEqual(rc, 1)
            self.assertIn("demo::b: did not run", out.getvalue())
            self.assertIn("expected 2 passed, got 1", out.getvalue())

    def test_run_suite_reports_all_failures_after_a_panic_stops_its_target(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            (root / "crates" / "app" / "tests" / "demo.rs").write_text(
                '#[test]\nfn a() { if !cfg!(target_os = "macos") { return; } }\n'
                '#[test]\nfn b() { if !cfg!(target_os = "macos") { return; } }\n'
                '#[test]\nfn c() { if !cfg!(target_os = "macos") { return; } }\n'
            )
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *--test\\ flows*) echo "PASS launch (0.0 s) "; echo "1 flows, 1 passed, 0 failed" ;;\n'
                '  *--exact*) echo "test c ... ok"; echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s" ;;\n'
                '  *) echo "test a ... ok"; echo "test b ... panicked at demo.rs:1:1:"; exit 101 ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mg.run_suite(root, [], "", 5, None)
            self.assertEqual(rc, 1)
            self.assertIn("demo::b: panicked", out.getvalue())
            self.assertNotIn("demo::c: did not run", out.getvalue())

    def test_run_suite_passes_when_every_listed_test_and_flow_runs(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *--test\\ flows*) echo "PASS launch (0.0 s) "; echo "1 flows, 1 passed, 0 failed" ;;\n'
                '  *) echo "test a ... ok"; echo "test b ... ok"; echo "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mg.run_suite(root, [], "", 5, None)
            self.assertEqual(rc, 0)
            self.assertIn("all 2 targets passed", out.getvalue())


if __name__ == "__main__":
    unittest.main()
