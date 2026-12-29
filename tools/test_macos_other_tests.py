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
import macos_other_tests as mo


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
    def test_lists_the_other_macos_only_tests_at_the_repo_head(self):
        files, targets, tests = mo.discover(mo.ROOT)
        self.assertEqual(len(files), len(targets))
        self.assertEqual(len(targets), 113)
        kinds = [mo.file_kind(path) for path in files]
        self.assertEqual(kinds.count("skip"), 28)
        self.assertEqual(kinds.count("crate"), 59)
        self.assertEqual(kinds.count("fn_cfg"), 20)
        self.assertEqual(kinds.count("mod_cfg"), 2)
        self.assertEqual(kinds.count("inline_cfg"), 4)
        self.assertIn("browsing_history", targets)
        self.assertIn("account_availability", targets)
        self.assertIn("s034", targets)
        for name in (
            "diff_content",
            "keyboard_shortcuts",
            "deep_link",
            "explore_mcp_side_tab",
            "navigation_state",
            "thread_git_actions",
        ):
            self.assertIn(name, targets)
        for name in (
            "tab_menu",
            "flows",
            "computer_use_native",
            "archived_chats",
            "diff_file_reads",
            "settings_git_family",
        ):
            self.assertNotIn(name, targets)
        self.assertEqual(len(tests), 510)
        applicable = [test for test in tests if test["mac_applicable"]]
        self.assertEqual(len(applicable), 503)
        applicable_ids = {f"{test['target']}::{test['name']}" for test in applicable}
        for test_id in (
            "s034::recorded_switch_writes_and_back_navigation",
            "diff_content::native::restored_wrapped_context_keeps_rows_and_headers_in_bounds",
            "keyboard_shortcuts::native::binding_capture_blocks_conflicts_and_applies_the_new_key",
            "deep_link::thread_link_opens_the_conversation",
            "explore_mcp_side_tab::explore_connected_apps_open_and_reuse_mcp_side_tabs",
            "navigation_state::stored_pins_and_seen_state_drive_the_marker_across_accounts",
            "thread_git_actions::failed_pr_creation_retains_the_description_and_local_changes",
        ):
            self.assertIn(test_id, applicable_ids)
        ignored = [test for test in tests if test["ignored"]]
        self.assertEqual(len(ignored), 7)
        account = {test["name"] for test in tests if test["target"] == "account_logout"}
        self.assertIn("signin_checks::managed_signin_restrictions_hide_methods_and_api_paste_submits_once", account)
        self.assertIn("signin_checks::bedrock_restart_requires_warning_confirmation", account)

    def test_every_exclusion_names_a_listed_test_with_a_reason_and_an_issue(self):
        _, _, tests = mo.discover(mo.ROOT)
        entries = mo.excluded_other_tests(mo.ROOT)
        expected, skipped = mo.expected_tests(tests, list(entries))
        for key in skipped:
            target = key.partition("::")[0]
            self.assertIn(target, expected)
        for key, entry in entries.items():
            self.assertRegex(entry.issue, r"^#\d+$", key)
            self.assertTrue(entry.owner, key)
            self.assertTrue(entry.reason, key)

    def test_shard_targets_partitions_every_target_once_and_balances_tests(self):
        _, targets, tests = mo.discover(mo.ROOT)
        expected, _ = mo.expected_tests(tests, list(mo.excluded_other_tests(mo.ROOT)))
        seen = []
        loads = []
        for shard in range(1, 4):
            chosen = mo.shard_targets(targets, expected, shard, 3)
            self.assertTrue(chosen)
            seen.extend(chosen)
            loads.append(sum(len(expected.get(target, [])) + 1 for target in chosen))
        self.assertEqual(sorted(seen), sorted(targets))
        self.assertEqual(len(seen), len(set(seen)))
        heaviest_target = max(len(expected.get(target, [])) + 1 for target in targets)
        self.assertLessEqual(max(loads) - min(loads), heaviest_target)

    def test_parse_shard_rejects_a_bad_value(self):
        self.assertEqual(mo.parse_shard("2/3"), (2, 3))
        with self.assertRaises(Exception):
            mo.parse_shard("4/3")


class Verification(unittest.TestCase):
    def test_passes_when_every_listed_test_reports_ok(self):
        output = cargo_output({"demo::a": "ok", "demo::b": "ok"}, 2, 0, 0)
        self.assertEqual(mo.verify_target("demo", output, ["a", "b"], set()), [])

    def test_uses_the_last_test_result_when_a_test_runs_a_nested_runner(self):
        output = (
            "running 2 tests\n"
            "test demo::a ... ok\n"
            "test demo::b ... ok\n"
            "running 1 test\ntest demo::b ... ok\n"
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s\n"
            "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n"
        )
        self.assertEqual(mo.verify_target("demo", output, ["a", "b"], set()), [])

    def test_fails_when_cargo_reports_zero_tests(self):
        output = cargo_output({}, 0, 0, 0)
        errors = mo.verify_target("demo", output, ["a"], set())
        self.assertIn("demo::a: did not run", errors)
        self.assertIn("demo: expected 1 passed, got 0", errors)

    def test_fails_when_a_test_returns_early_on_macos(self):
        output = cargo_output({"demo::a": "ok"}, 1, 0, 0) + "skipped demo: the Metal replay requires macOS\n"
        errors = mo.verify_target("demo", output, ["a"], set())
        self.assertIn("demo: demo returned early with skip_unless_macos", errors)

    def test_fails_when_a_listed_test_is_ignored_or_failed(self):
        output = cargo_output({"demo::a": "ignored", "demo::b": "FAILED"}, 0, 1, 1)
        errors = mo.verify_target("demo", output, ["a", "b"], set())
        self.assertIn("demo::a: ignored", errors)
        self.assertIn("demo::b: FAILED", errors)

    def test_run_suite_refuses_to_run_off_macos(self):
        out = io.StringIO()
        with mock.patch.object(mo.sys, "platform", "linux"):
            with contextlib.redirect_stdout(out):
                rc = mo.run_suite(mo.ROOT, [], 5, None, 1, 1)
        self.assertEqual(rc, 1)
        self.assertIn("must run on macOS", out.getvalue())


class EndToEnd(unittest.TestCase):
    def make_root(self, base):
        root = Path(base)
        tests = root / "crates" / "app" / "tests"
        tests.mkdir(parents=True)
        (tests / "skip_demo.rs").write_text(
            '#[test]\nfn a() { skip_unless_macos!("skip_demo"); }\n'
            '#[test]\nfn b() -> Result<()> { skip_unless_macos!("skip_demo"); Ok(()) }\n'
        )
        (tests / "crate_demo.rs").write_text(
            '#![cfg(target_os = "macos")]\n'
            '#[test]\nfn c() {}\n'
            '#[test]\n#[ignore = "manual"]\nfn d() {}\n'
        )
        return root

    def fake_cargo(self, base, body, prebuild="exit 0"):
        bin_dir = Path(base) / "bin"
        bin_dir.mkdir()
        cargo = bin_dir / "cargo"
        cargo.write_text(
            "#!/bin/sh\ncase \"$*\" in *--no-run*) " + prebuild + " ;; esac\n" + body
        )
        cargo.chmod(cargo.stat().st_mode | stat.S_IXUSR)
        return bin_dir

    def test_run_suite_discovers_per_function_macos_cfg_files(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = Path(tmp)
            tests = root / "crates" / "app" / "tests"
            tests.mkdir(parents=True)
            (tests / "fn_cfg_demo.rs").write_text(
                "#[test]\nfn shared() {}\n"
                '#[test]\n#[cfg(target_os = "macos")]\nfn mac_after_test() {}\n'
                '#[cfg(target_os = "macos")]\n#[test]\nfn mac_before_test() {}\n'
                '#[cfg(not(target_os = "macos"))]\n#[test]\nfn non_mac_only() {}\n'
            )
            (tests / "non_mac_demo.rs").write_text(
                '#[cfg(not(target_os = "macos"))]\n#[test]\nfn only_linux() {}\n'
            )
            (tests / "guarded_demo.rs").write_text(
                '#[cfg(target_os = "macos")]\n#[test]\n'
                'fn g() { if !cfg!(target_os = "macos") { return; } }\n'
            )
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *" fn_cfg_demo::"*) echo "test fn_cfg_demo::shared ... ok"; '
                'echo "test fn_cfg_demo::mac_after_test ... ok"; '
                'echo "test fn_cfg_demo::mac_before_test ... ok"; '
                'echo "test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *non_mac_demo*|*guarded_demo*) echo "UNEXPECTED TARGET"; exit 2 ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 0)
            self.assertIn("1 fn-level", out.getvalue())
            self.assertIn("all 1 targets passed; 3 listed tests ran", out.getvalue())

    def test_run_suite_discovers_mod_and_inline_macos_cfg_files(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = Path(tmp)
            tests = root / "crates" / "app" / "tests"
            tests.mkdir(parents=True)
            (tests / "mod_cfg_demo.rs").write_text(
                "#[test]\nfn shared() {}\n"
                '#[cfg(target_os = "macos")]\nmod mac_native_checks_long_name {\n'
                "    #[test]\n    fn m() {}\n}\n"
            )
            (tests / "inline_cfg_demo.rs").write_text(
                "#[test]\nfn check() {\n"
                '    #[cfg(target_os = "macos")]\n    {\n        assert!(true);\n    }\n}\n'
            )
            (tests / "helper_only_demo.rs").write_text(
                '#[cfg(target_os = "macos")]\nuse crate::common;\n'
                "#[test]\nfn plain() {\n"
                '    #[cfg(target_os = "macos")]\n    common::install_panic_hook();\n}\n'
            )
            (tests / "non_mac_mod_demo.rs").write_text(
                '#[cfg(not(target_os = "macos"))]\nmod other {\n'
                "    #[test]\n    fn linux() {}\n}\n"
            )
            (tests / "guarded_mod_demo.rs").write_text(
                '#[cfg(target_os = "macos")]\nmod native {\n'
                '    #[test]\n    fn g() { if !cfg!(target_os = "macos") { return; } }\n}\n'
            )
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *" mod_cfg_demo::"*) echo "test mod_cfg_demo::shared ... ok"; '
                'echo "test mod_cfg_demo::mac_native_checks_long_name::m ... ok"; '
                'echo "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *" inline_cfg_demo::"*) echo "test inline_cfg_demo::check ... ok"; '
                'echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *helper_only_demo*|*non_mac_mod_demo*|*guarded_mod_demo*) echo "UNEXPECTED TARGET"; exit 2 ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 0)
            self.assertIn("1 mod-level, 1 inline", out.getvalue())
            self.assertIn("all 2 targets passed; 3 listed tests ran", out.getvalue())

    def test_run_suite_skips_a_target_whose_only_tests_are_ignored(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            tests = root / "crates" / "app" / "tests"
            (tests / "empty_demo.rs").write_text(
                '#![cfg(target_os = "macos")]\n'
                '#[test]\n#[ignore = "manual"]\nfn e() {}\n'
            )
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *" skip_demo::"*) echo "test skip_demo::a ... ok"; echo "test skip_demo::b ... ok"; echo "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *" crate_demo::"*) echo "test crate_demo::c ... ok"; echo "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *empty_demo*) echo "UNEXPECTED empty_demo run"; exit 2 ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 0)
            self.assertIn("skip empty_demo: no non-ignored macOS tests", out.getvalue())
            self.assertIn("all 2 targets passed; 3 listed tests ran", out.getvalue())

    def test_run_suite_passes_when_every_listed_test_runs(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *" skip_demo::"*) echo "test skip_demo::a ... ok"; echo "test skip_demo::b ... ok"; echo "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *" crate_demo::"*) echo "test crate_demo::c ... ok"; echo "test result: ok. 1 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 0)
            self.assertIn("all 2 targets passed; 3 listed tests ran", out.getvalue())

    def test_run_suite_fails_on_zero_tests_and_skip_notices(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *" skip_demo::"*) echo "skipped skip_demo: the Metal replay requires macOS" >&2; echo "test skip_demo::a ... ok"; echo "test skip_demo::b ... ok"; echo "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *" crate_demo::"*) echo "test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 1)
            self.assertIn("skip_demo: skip_demo returned early with skip_unless_macos", out.getvalue())
            self.assertIn("crate_demo::c: did not run", out.getvalue())

    def test_run_suite_reports_a_compile_error_without_rerunning_each_test(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *--exact*) echo "UNEXPECTED PER-TEST RERUN"; exit 2 ;;\n'
                '  *" crate_demo::"*) echo "error[E0425]: cannot find value" >&2; exit 101 ;;\n'
                '  *) echo "test skip_demo::a ... ok"; echo "test skip_demo::b ... ok"; echo "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 1)
            self.assertIn("crate_demo: cargo test exited 101", out.getvalue())
            self.assertNotIn("UNEXPECTED PER-TEST RERUN", out.getvalue())

    def test_run_suite_reports_failures_after_a_panic_stops_its_target(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = Path(tmp)
            tests = root / "crates" / "app" / "tests"
            tests.mkdir(parents=True)
            (tests / "demo.rs").write_text(
                '#![cfg(target_os = "macos")]\n'
                "#[test]\nfn a() {}\n#[test]\nfn b() {}\n#[test]\nfn c() {}\n"
            )
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *--exact*) echo "test demo::c ... ok"; echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 1 filtered out; finished in 0.00s" ;;\n'
                '  *) echo "test demo::a ... ok"; echo "test demo::b ... panicked at demo.rs:1:1:"; exit 101 ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 1)
            self.assertIn("demo::b: panicked", out.getvalue())
            self.assertNotIn("demo::c: did not run", out.getvalue())

    def test_run_suite_fails_before_running_targets_when_the_prebuild_fails(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = self.make_root(tmp)
            bin_dir = self.fake_cargo(
                tmp,
                'echo "UNEXPECTED TARGET RUN"; exit 2\n',
                prebuild='echo "error[E0425]: cannot find value" >&2; exit 101',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 5, None, 1, 1, require_macos=False, build_timeout=5)
            self.assertEqual(rc, 1)
            self.assertIn("build exited 101", out.getvalue())
            self.assertNotIn("UNEXPECTED TARGET RUN", out.getvalue())

    def test_run_suite_names_a_hanging_test_and_reruns_the_rest_individually(self):
        with tempfile.TemporaryDirectory(dir=Path.home()) as tmp:
            root = Path(tmp)
            tests = root / "crates" / "app" / "tests"
            tests.mkdir(parents=True)
            (tests / "demo.rs").write_text(
                '#![cfg(target_os = "macos")]\n'
                "#[test]\nfn a() {}\n#[test]\nfn b() {}\n#[test]\nfn c() {}\n"
            )
            bin_dir = self.fake_cargo(
                tmp,
                'case "$*" in\n'
                '  *" demo::b --exact"*) echo "test demo::b ... ok"; echo "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s" ;;\n'
                '  *" demo::c --exact"*) echo "test demo::c ... "; sleep 5 ;;\n'
                '  *) echo "test demo::a ... ok"; echo "test demo::b ... "; sleep 5 ;;\n'
                'esac\n',
            )
            env = {"PATH": f"{bin_dir}:{os.environ['PATH']}"}
            out = io.StringIO()
            with mock.patch.dict(os.environ, env), contextlib.redirect_stdout(out):
                rc = mo.run_suite(root, [], 1, None, 1, 1, require_macos=False)
            self.assertEqual(rc, 1)
            self.assertIn("demo::c: timed out", out.getvalue())
            self.assertNotIn("demo::a: did not run", out.getvalue())
            self.assertNotIn("demo::b: did not run", out.getvalue())


if __name__ == "__main__":
    unittest.main()
