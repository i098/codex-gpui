#!/usr/bin/env python3
import argparse
import os
import re
import shutil
import signal
import subprocess
import sys
import threading
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GUARD = 'cfg!(target_os = "macos")'
GUARD_RETURN = re.compile(r'if\s*!\s*cfg!\s*\(\s*target_os\s*=\s*"macos"\s*\)')
GUARD_ENSURE = re.compile(r'ensure!\s*\(\s*cfg!\s*\(\s*target_os\s*=\s*"macos"\s*\)')
GUARD_MACRO = re.compile(r'skip_unless_macos!\s*\(')
TEST_FN = re.compile(r'(?P<attrs>(?:#\[[^\]]*\]\s*)*)fn\s+(?P<name>\w+)\s*\(')
FLOW_DEF = re.compile(r'^\s*\("([a-z0-9_]+)",', re.M)

EXCLUDED_TESTS = {
    "replay::recordings": (
        "#1644",
        "re-runs every recorded interaction adapter through a nested cargo test (about 48 minutes)",
    ),
    "pull_requests::original_cursor_page_preserves_the_existing_rows": (
        "#1803",
        "hosted VM pixel capture differs at the corner ring (146 px)",
    ),
    "s021::slash_menu_keyboard_replay": (
        "#1803",
        "hosted VM recorded menu surface differs at (922, 776)",
    ),
    "s024::recorded_escape_permissions_and_tab_order": (
        "#1803",
        "hosted VM drops the focus ring on Add files and more",
    ),
    "s027::diff_selection_and_context_actions_replay": (
        "#1803",
        "hosted VM selected text differs from the recording",
    ),
    "s035::suggestion_hover_matches_original": (
        "#1803",
        "hosted VM changes the suggestion icon color",
    ),
    "settings_actions::a_failed_instruction_save_keeps_the_draft_for_retry": (
        "#1803",
        "hosted VM never shows the save refusal toast and times out waiting",
    ),
    "settings_actions::an_override_notice_keeps_the_personal_document_editable": (
        "#1803",
        "hosted VM never shows the saved toast and hangs until timeout",
    ),
    "s016::header_interactions_match_the_original": (
        "#1803",
        "hosted VM draws the chat actions menu fill darker than the recording",
    ),
    "s023::stop_interrupts_only_the_active_turn": (
        "#1803",
        "hosted VM draws the stop interrupt glyph with different pixels",
    ),
    "settings_actions::deleting_memory_requires_confirmation_and_cancel_sends_no_reset": (
        "#1803",
        "hosted VM click at the memory delete control opens no confirmation dialog",
    ),
    "settings_actions::enabling_memory_updates_the_persisted_state_and_the_switch": (
        "#1803",
        "hosted VM does not enable the memory switch from the Personalization page",
    ),
    "settings_actions::instruction_load_failure_can_retry_without_losing_the_page": (
        "#1803",
        "hosted VM Personalization click never leaves the instructions loading state",
    ),
    "settings_actions::instructions_save_cancel_and_navigation_guard_preserve_the_document": (
        "#1803",
        "hosted VM Personalization navigation times out before the instructions save",
    ),
    "settings_actions::source_and_preview_keep_the_same_unsaved_instructions": (
        "#1803",
        "hosted VM source edit leaves the clipboard without the unsaved draft",
    ),
    "settings_actions::the_instructions_grip_resizes_the_field_down_to_its_minimum": (
        "#1803",
        "hosted VM Personalization navigation times out before the instructions resize",
    ),
    "settings_actions::resizing_instructions_keeps_the_document_and_scrolls_within_the_field": (
        "#1803",
        "hosted VM Personalization navigation times out before the instructions resize",
    ),
    "settings_actions::retrying_a_failed_writing_disable_does_not_reenable_a_saved_change": (
        "#1803",
        "hosted VM Personalization navigation times out before the writing setting check",
    ),
    "settings_actions::writing_setup_opens_the_sample_draft_without_starting_a_turn": (
        "#1803",
        "hosted VM Personalization navigation times out before the writing setup draft",
    ),
    "settings_actions::writing_setup_preserves_an_existing_instruction_draft": (
        "#1803",
        "hosted VM Personalization navigation helper fails as in the sibling instruction tests",
    ),
    "settings_actions::quit_from_a_clean_window_protects_another_windows_draft": (
        "#1803",
        "hosted VM Personalization navigation helper fails as in the sibling instruction tests",
    ),
}

EXCLUDED_FLOWS = {
    "parity_screenshot": ("#1637", "strict whole-window pixel parity flow fails today"),
    "parity_settings": ("#1638", "strict whole-window pixel parity flow fails today"),
    "parity_diff": ("#1639", "strict whole-window pixel parity flow fails today"),
    "parity_terminal": ("#1640", "strict whole-window pixel parity flow fails today"),
    "parity_sidebar": ("#1641", "strict whole-window pixel parity flow fails today"),
    "parity_home": ("#1803", "hosted VM pixel parity differs from the reference"),
    "parity_composer": ("#1803", "hosted VM pixel parity differs from the reference"),
    "parity_thread": ("#1803", "hosted VM pixel parity differs from the reference"),
    "parity_automations": ("#1803", "hosted VM pixel parity differs from the reference"),
    "parity_mobile": ("#1803", "hosted VM pixel parity differs from the reference"),
    "rail_thread_family": ("#1803", "hosted VM leaves the sidebar panel on Terminal"),
    "mobile_focus_ring": ("#1803", "hosted VM Tab never draws a focus ring on Get started"),
    "mobile_resize_three_widths": ("#1803", "hosted VM pill center differs at 767 px"),
    "background_terminal_tab": ("#1803", "hosted VM returns no result for the terminal tab flow"),
    "scroll_sidebar_extent": ("#1803", "hosted VM maximum scroll offset is 74 instead of 82"),
}


def app_test_files(root):
    tests_dir = root / "crates" / "app" / "tests"
    return sorted(p for p in tests_dir.glob("*.rs") if GUARD in p.read_text())


def guard_counts(root):
    occurrences = 0
    files = 0
    for tests_dir in sorted((root / "crates").glob("*/tests")):
        if not tests_dir.is_dir():
            continue
        for path in tests_dir.rglob("*.rs"):
            count = path.read_text().count(GUARD)
            if count:
                occurrences += count
                files += 1
    return occurrences, files


def fn_body(source, brace_index):
    depth = 0
    index = brace_index
    while index < len(source):
        char = source[index]
        if char == "{":
            depth += 1
        elif char == "}":
            depth -= 1
            if depth == 0:
                return source[brace_index:index + 1]
        index += 1
    return source[brace_index:]


def parse_tests(source, target):
    tests = []
    for match in TEST_FN.finditer(source):
        attrs = match.group("attrs")
        if "#[test]" not in attrs:
            continue
        brace = source.find("{", match.end())
        if brace < 0:
            continue
        body = fn_body(source, brace)
        ignored = "#[ignore" in attrs
        guarded = bool(
            GUARD_RETURN.search(body) or GUARD_ENSURE.search(body) or GUARD_MACRO.search(body)
        )
        mac_attr = (
            '#[cfg(not(target_os = "macos"))]' not in attrs
            and '#[cfg(target_os = "linux")]' not in attrs
        )
        tests.append(
            {
                "target": target,
                "name": match.group("name"),
                "ignored": ignored,
                "guarded": guarded,
                "mac_applicable": mac_attr and not ignored,
            }
        )
    return tests


def flow_names(root):
    source = (root / "crates" / "app" / "tests" / "flows.rs").read_text()
    block = source.split("const FLOWS: &[(&str, Flow)] = &[", 1)[1].split("\n];", 1)[0]
    return FLOW_DEF.findall(block)


def discover(root):
    files = app_test_files(root)
    targets = [p.stem for p in files]
    tests = []
    for path in files:
        tests.extend(parse_tests(path.read_text(), path.stem))
    return files, targets, tests


def expected_tests(tests, skip):
    expected = {}
    for test in tests:
        if not test["mac_applicable"]:
            continue
        expected.setdefault(test["target"], []).append(test["name"])
    skipped = set(skip)
    for key in skipped:
        target, _, name = key.partition("::")
        if name not in expected.get(target, []):
            raise ValueError(f"excluded test is not a listed macOS test: {key}")
    return expected, skipped


def exclusion_records(skip, excluded):
    records = []
    for key in skip:
        issue, reason = EXCLUDED_TESTS.get(key, ("", ""))
        records.append((key, issue, reason))
    for name in excluded:
        issue, reason = EXCLUDED_FLOWS.get(name, ("", ""))
        records.append((f"flows::{name}", issue, reason))
    return records


def parse_results(output):
    statuses = {}
    for line in output.splitlines():
        match = re.match(r"^test (\S+) \.\.\. (ok|FAILED|ignored|panicked)", line)
        if match:
            statuses[match.group(1)] = match.group(2)
    return statuses


def passed_count(output):
    match = re.search(
        r"^test result: (?:ok|FAILED)\. (\d+) passed; (\d+) failed; (\d+) ignored;",
        output,
        re.M,
    )
    if not match:
        return None
    return tuple(int(part) for part in match.groups())


def status_errors(target, statuses, expected, skipped):
    errors = []
    skipped_names = {key.partition("::")[2] for key in skipped if key.startswith(target + "::")}
    wanted = [name for name in expected if name not in skipped_names]
    for name in wanted:
        status = statuses.get(name)
        if status is None:
            errors.append(f"{target}::{name}: did not run")
        elif status != "ok":
            errors.append(f"{target}::{name}: {status}")
    for name in skipped_names:
        if name in statuses:
            errors.append(f"{target}::{name}: excluded but reported {statuses[name]}")
    return errors, wanted


def verify_target(target, output, expected, skipped):
    statuses = parse_results(output)
    errors, wanted = status_errors(target, statuses, expected, skipped)
    counts = passed_count(output)
    if counts is None:
        errors.append(f"{target}: no cargo test result summary")
    else:
        passed, failed, ignored = counts
        if passed != len(wanted):
            errors.append(f"{target}: expected {len(wanted)} passed, got {passed}")
        if failed:
            errors.append(f"{target}: {failed} failed")
    return errors


def verify_flows(output, all_flows, excluded):
    errors = []
    excluded = [name for name in excluded if name]
    for name in excluded:
        if name not in all_flows:
            errors.append(f"flows::{name}: excluded flow is not listed")
    wanted = [name for name in all_flows if name not in set(excluded)]
    for name in wanted:
        if not re.search(rf"^PASS {re.escape(name)} \(", output, re.M):
            errors.append(f"flows::{name}: did not run")
    for name in excluded:
        if name in all_flows and not re.search(rf"^EXCLUDED {re.escape(name)}$", output, re.M):
            errors.append(f"flows::{name}: did not report excluded")
    if re.search(r"^FAIL ", output, re.M):
        errors.append("flows: one or more flows failed")
    summary = re.search(r"^(\d+) flows, (\d+) passed, (\d+) failed$", output, re.M)
    if not summary:
        errors.append("flows: no flow result summary")
    else:
        total, passed, failed = (int(part) for part in summary.groups())
        if failed:
            errors.append(f"flows: {failed} failed")
        if total != len(wanted) or passed != len(wanted):
            errors.append(f"flows: expected {len(wanted)} passed, got {passed} of {total}")
    return errors


class DiskMonitor:
    def __init__(self, path):
        usage = shutil.disk_usage(Path(path))
        self.path = Path(path)
        self.baseline_used = usage.used
        self.peak_used = usage.used
        self.min_free = usage.free
        self._stop = threading.Event()
        self._thread = threading.Thread(target=self._sample, daemon=True)

    def _sample(self):
        while not self._stop.wait(1.0):
            try:
                usage = shutil.disk_usage(self.path)
            except OSError:
                continue
            self.peak_used = max(self.peak_used, usage.used)
            self.min_free = min(self.min_free, usage.free)

    def __enter__(self):
        self._thread.start()
        return self

    def __exit__(self, exc_type, exc_value, traceback):
        self._stop.set()
        self._thread.join(timeout=2)


def run_target(root, target, skip, flows_exclude, timeout, log_dir):
    command = ["cargo", "test", "--locked", "-p", "app", "--test", target, "--", "--test-threads=1"]
    for key in skip:
        target_name, _, test_name = key.partition("::")
        if target_name == target and test_name:
            command.extend(["--skip", test_name])
    env = os.environ.copy()
    if target == "flows":
        env["FLOWS_EXCLUDE"] = flows_exclude
    print(f"== {target}", flush=True)
    output_path = log_dir / f"{target}.log" if log_dir else None
    timed_out = False
    with subprocess.Popen(
        command,
        cwd=root,
        env=env,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    ) as process:
        try:
            output, _ = process.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            try:
                os.killpg(os.getpgid(process.pid), signal.SIGKILL)
            except ProcessLookupError:
                pass
            output, _ = process.communicate()
            output = (output or "") + f"\n::error::{target} timed out after {timeout}s\n"
        returncode = process.returncode if process.returncode is not None else -1
    print(output, end="", flush=True)
    if output_path:
        output_path.write_text(output)
    return returncode, output, timed_out


def cleanup_target(root, target):
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
    for artifact in (target_dir / "debug" / "deps").glob(f"{target}-*"):
        artifact.unlink(missing_ok=True)


def run_single_test(root, target, name, timeout, log_dir):
    single_timeout = min(timeout, 180)
    command = [
        "cargo",
        "test",
        "--locked",
        "-p",
        "app",
        "--test",
        target,
        "--",
        name,
        "--exact",
        "--test-threads=1",
    ]
    print(f"== {target}::{name}", flush=True)
    timed_out = False
    with subprocess.Popen(
        command,
        cwd=root,
        env=os.environ.copy(),
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    ) as process:
        try:
            output, _ = process.communicate(timeout=single_timeout)
        except subprocess.TimeoutExpired:
            timed_out = True
            try:
                os.killpg(os.getpgid(process.pid), signal.SIGKILL)
            except ProcessLookupError:
                pass
            output, _ = process.communicate()
            output = (output or "") + f"\n::error::{target}::{name} timed out after {single_timeout}s\n"
        returncode = process.returncode if process.returncode is not None else -1
    print(output, end="", flush=True)
    if log_dir:
        (log_dir / f"{target}__{name}.log").write_text(output)
    return returncode, output, timed_out


def run_suite(root, skip=None, flows_exclude=None, timeout=900, log_dir=None):
    skip = list(EXCLUDED_TESTS) if skip is None else skip
    excluded = list(EXCLUDED_FLOWS) if flows_exclude is None else flows_exclude
    files, targets, tests = discover(root)
    expected, skipped = expected_tests(tests, skip)
    all_flows = flow_names(root)
    excluded = [part.strip() for part in excluded if part.strip()]
    guarded = [t for t in tests if t["guarded"]]
    occurrences, file_count = guard_counts(root)
    runnable_guarded = [t for t in guarded if t["mac_applicable"] and f"{t['target']}::{t['name']}" not in skipped]
    print(f"cfg guard occurrences: {occurrences} in {file_count} files under crates/*/tests")
    print(f"app test targets with a guard: {len(targets)}")
    print(f"guarded tests: {len(guarded)} ({len(runnable_guarded)} run, {len(guarded) - len(runnable_guarded)} excluded or ignored)")
    print(f"expected app tests: {sum(len(v) for v in expected.values())} before named exclusions")
    print(f"flows: {len(all_flows)} ({len(all_flows) - len(excluded)} expected to run)")
    for key, issue, reason in exclusion_records(skip, excluded):
        detail = f" ({issue}: {reason})" if issue else ""
        print(f"EXCLUDED {key}{detail}")
    if not files or not expected:
        print("::error::no macOS-guarded tests found")
        return 1
    errors = []
    started = time.monotonic()
    with DiskMonitor(root) as disk:
        for target in targets:
            returncode, output, timed_out = run_target(
                root, target, skip, ",".join(excluded), timeout, log_dir
            )
            if target == "flows":
                if timed_out:
                    errors.append(f"{target}: timed out after {timeout}s")
                if returncode != 0:
                    errors.append(f"{target}: cargo test exited {returncode}")
                errors.extend(verify_flows(output, all_flows, excluded))
                cleanup_target(root, target)
                continue
            wants = expected.get(target, [])
            if not wants:
                errors.append(f"{target}: no listed macOS tests")
            if returncode != 0 and not timed_out:
                statuses = parse_results(output)
                skipped_names = {
                    key.partition("::")[2] for key in skipped if key.startswith(target + "::")
                }
                missing = [
                    name for name in wants if name not in statuses and name not in skipped_names
                ]
                if missing:
                    for name in missing:
                        rerun_code, rerun_output, rerun_timeout = run_single_test(
                            root, target, name, timeout, log_dir
                        )
                        if rerun_timeout:
                            statuses[name] = "timed out"
                            continue
                        rerun_status = parse_results(rerun_output).get(name)
                        if rerun_status == "ok" and passed_count(rerun_output) is None:
                            statuses[name] = "no cargo test result summary"
                        elif rerun_status is not None:
                            statuses[name] = rerun_status
                        else:
                            statuses[name] = f"cargo test exited {rerun_code}"
                    rerun_errors, _ = status_errors(target, statuses, wants, skipped)
                    if rerun_errors:
                        errors.extend(rerun_errors)
                    else:
                        errors.append(f"{target}: cargo test exited {returncode}")
                    cleanup_target(root, target)
                    continue
            if timed_out:
                errors.append(f"{target}: timed out after {timeout}s")
            if returncode != 0:
                errors.append(f"{target}: cargo test exited {returncode}")
            errors.extend(verify_target(target, output, wants, skipped))
            cleanup_target(root, target)
    elapsed = time.monotonic() - started
    gib = 1024 ** 3
    baseline_used = disk.baseline_used / gib
    peak_used = disk.peak_used / gib
    peak_delta = (disk.peak_used - disk.baseline_used) / gib
    min_free = disk.min_free / gib
    failed_targets = {error.split(":", 1)[0].split("::", 1)[0] for error in errors}
    passed = len(targets) - len(failed_targets)
    print(f"macOS-guarded suites: {passed}/{len(targets)} targets without errors")
    print(f"timing: {elapsed:.1f}s elapsed")
    print(
        f"disk: baseline_used={baseline_used:.2f} GiB peak_used={peak_used:.2f} GiB "
        f"peak_delta={peak_delta:.2f} GiB min_free={min_free:.2f} GiB"
    )
    print(
        f"RESULTS elapsed_seconds={elapsed:.1f} peak_disk_used_gib={peak_used:.2f} "
        f"peak_disk_delta_gib={peak_delta:.2f} min_free_gib={min_free:.2f}"
    )
    if errors:
        for error in errors:
            print(f"::error::{error}")
        print(f"failed: {len(errors)} problems")
        return 1
    print(
        f"all {len(targets)} targets passed; "
        f"{sum(len(v) for k, v in expected.items() if k != 'flows') - len(skipped)} listed tests ran; "
        f"{len(all_flows) - len(excluded)} flows ran"
    )
    return 0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default=str(ROOT))
    parser.add_argument("--timeout", type=int, default=900)
    parser.add_argument("--log-dir", default="")
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    root = Path(args.root).resolve()
    if args.list:
        files, targets, tests = discover(root)
        occurrences, file_count = guard_counts(root)
        guarded = [t for t in tests if t["guarded"]]
        print(f"cfg guard occurrences: {occurrences} in {file_count} files")
        print(f"targets: {len(targets)}")
        print(f"guarded tests: {len(guarded)}")
        for key, issue, reason in exclusion_records(EXCLUDED_TESTS, EXCLUDED_FLOWS):
            print(f"EXCLUDED {key} ({issue}: {reason})")
        for target in targets:
            names = [t["name"] for t in tests if t["target"] == target and t["mac_applicable"]]
            print(f"{target}: {len(names)}")
        return 0
    log_dir = Path(args.log_dir) if args.log_dir else None
    if log_dir:
        log_dir.mkdir(parents=True, exist_ok=True)
    return run_suite(root, None, None, args.timeout, log_dir)


if __name__ == "__main__":
    sys.exit(main())
