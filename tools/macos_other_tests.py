#!/usr/bin/env python3
import argparse
import os
import re
import signal
import subprocess
import sys
import time
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import macos_guarded_tests as guarded

ROOT = Path(__file__).resolve().parent.parent
GUARD = 'cfg!(target_os = "macos")'
CRATE_GUARD = re.compile(r'#!\[cfg\(target_os\s*=\s*"macos"\)\]')
SKIP_MACRO = "skip_unless_macos!"
SKIP_NOTICE = re.compile(r"^skipped (\S+): the Metal replay requires macOS$", re.M)

EXCLUDED_OTHER_TESTS = {
    "f3c::changing_models_preserves_an_explicit_approval_choice": (
        "#1803",
        "hosted VM hangs waiting for the model approval dialog",
    ),
    "git_commit::native_branch_controls_preserve_drafts_and_protect_changes": (
        "#1803",
        "hosted VM hangs at the native branch controls",
    ),
    "terminal_states::home_terminal_shortcuts_preserve_the_shell_and_project_directory": (
        "#1803",
        "hosted VM hangs waiting for terminal shortcut state",
    ),
}


def other_test_files(root):
    tests_dir = root / "crates" / "app" / "tests"
    files = []
    for path in sorted(tests_dir.glob("*.rs")):
        text = path.read_text()
        if GUARD in text:
            continue
        if SKIP_MACRO in text or CRATE_GUARD.search(text):
            files.append(path)
    return files


def file_kind(path):
    text = path.read_text()
    if CRATE_GUARD.search(text) and SKIP_MACRO in text:
        return "crate+skip"
    if CRATE_GUARD.search(text):
        return "crate"
    if SKIP_MACRO in text:
        return "skip"
    return "plain"


def discover(root):
    files = other_test_files(root)
    targets = [path.stem for path in files]
    tests = []
    for path in files:
        kind = file_kind(path)
        for test in guarded.parse_tests(path.read_text(), path.stem):
            test["kind"] = kind
            tests.append(test)
    return files, targets, tests


def expected_tests(tests, skip):
    return guarded.expected_tests(tests, skip)


def parse_shard(value):
    match = re.fullmatch(r"(\d+)/(\d+)", value)
    if not match:
        raise argparse.ArgumentTypeError(f"shard must be INDEX/TOTAL, got {value!r}")
    shard, shards = (int(part) for part in match.groups())
    if shards < 1 or shard < 1 or shard > shards:
        raise argparse.ArgumentTypeError(f"shard out of range: {value!r}")
    return shard, shards


def shard_targets(targets, expected, shard, shards):
    if shards < 1 or shard < 1 or shard > shards:
        raise ValueError(f"shard {shard}/{shards} is out of range")
    bins = [[] for _ in range(shards)]
    loads = [0] * shards
    ranked = sorted(targets, key=lambda name: (-(len(expected.get(name, [])) + 1), name))
    for target in ranked:
        slot = min(range(shards), key=lambda index: (loads[index], index))
        bins[slot].append(target)
        loads[slot] += len(expected.get(target, [])) + 1
    return sorted(bins[shard - 1])


def skip_notice_errors(target, output):
    names = list(dict.fromkeys(SKIP_NOTICE.findall(output)))
    return [f"{target}: {name} returned early with skip_unless_macos" for name in names]


def verify_target(target, output, expected, skipped):
    errors = guarded.verify_target(target, output, expected, skipped)
    errors.extend(skip_notice_errors(target, output))
    return errors


def exclusion_records(skip):
    records = []
    for key in skip:
        issue, reason = EXCLUDED_OTHER_TESTS.get(key, ("", ""))
        records.append((key, issue, reason))
    return records


def build_targets(root, targets, timeout):
    command = ["cargo", "test", "--locked", "-p", "app", "--no-run"]
    for target in targets:
        command.extend(["--test", target])
    print(f"== build {len(targets)} targets", flush=True)
    with subprocess.Popen(
        command,
        cwd=root,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        start_new_session=True,
    ) as process:
        try:
            output, _ = process.communicate(timeout=timeout)
            timed_out = False
        except subprocess.TimeoutExpired:
            timed_out = True
            try:
                os.killpg(os.getpgid(process.pid), signal.SIGKILL)
            except ProcessLookupError:
                pass
            output, _ = process.communicate()
        returncode = process.returncode if process.returncode is not None else -1
    print(output or "", end="", flush=True)
    return returncode, output or "", timed_out


def rerun_missing(root, target, names, timeout, log_dir):
    statuses = {}
    for name in names:
        rerun_code, rerun_output, rerun_timeout = guarded.run_single_test(
            root, target, name, min(timeout, 60), log_dir
        )
        if rerun_timeout:
            statuses[name] = "timed out"
            continue
        rerun_status = guarded.parse_results(rerun_output).get(name)
        notices = SKIP_NOTICE.findall(rerun_output)
        if rerun_status == "ok" and notices:
            statuses[name] = "returned early with skip_unless_macos"
        elif rerun_status == "ok" and guarded.passed_count(rerun_output) is None:
            statuses[name] = "no cargo test result summary"
        elif rerun_status is not None:
            statuses[name] = rerun_status
        else:
            statuses[name] = f"cargo test exited {rerun_code}"
    return statuses


def run_suite(
    root,
    skip=None,
    timeout=240,
    log_dir=None,
    shard=1,
    shards=1,
    require_macos=True,
    build_timeout=1200,
):
    skip = list(EXCLUDED_OTHER_TESTS) if skip is None else skip
    if require_macos and sys.platform != "darwin":
        print("::error::macOS-only app tests must run on macOS")
        print("failed: 1 problems")
        return 1
    files, targets, tests = discover(root)
    expected, skipped = expected_tests(tests, skip)
    selected = shard_targets(targets, expected, shard, shards)
    skip_files = sum(1 for path in files if file_kind(path) == "skip")
    crate_files = sum(1 for path in files if file_kind(path) == "crate")
    ignored = sum(1 for test in tests if test["ignored"])
    selected_expected = sum(len(expected.get(target, [])) for target in selected)
    selected_skipped = sum(1 for key in skipped if key.partition("::")[0] in set(selected))
    print(f"macOS-only app test files: {len(files)} ({skip_files} skip_unless_macos, {crate_files} crate-level)")
    print(f"app test targets without a cfg! guard: {len(targets)}")
    print(f"tests: {len(tests)} total, {sum(len(v) for v in expected.values())} expected, {ignored} ignored, {len(skipped)} excluded")
    print(f"shard {shard}/{shards}: {len(selected)} targets, {selected_expected - selected_skipped} tests expected to run")
    for key, issue, reason in exclusion_records(skip):
        issue_text = f" ({issue}: {reason})" if issue else ""
        print(f"EXCLUDED-OTHER {key}{issue_text}")
    if not files or not expected:
        print("::error::no other macOS-only app tests found")
        return 1
    errors = []
    runnable = [target for target in selected if expected.get(target)]
    for target in selected:
        if not expected.get(target):
            print(f"skip {target}: no non-ignored macOS tests", flush=True)
    started = time.monotonic()
    build_failed = False
    with guarded.DiskMonitor(root) as disk:
        if runnable:
            build_code, _, build_timed_out = build_targets(root, runnable, build_timeout)
            if build_timed_out:
                errors.append(f"build timed out after {build_timeout}s")
                build_failed = True
            elif build_code != 0:
                errors.append(f"build exited {build_code}")
                build_failed = True
        if not build_failed:
            for target in runnable:
                returncode, output, timed_out = guarded.run_target(root, target, skip, "", timeout, log_dir)
                wants = expected.get(target, [])
                skipped_names = {
                    key.partition("::")[2] for key in skipped if key.startswith(target + "::")
                }
                if timed_out:
                    errors.append(f"{target}: timed out after {timeout}s")
                    statuses = guarded.parse_results(output)
                    running = set(re.findall(r"^test (\S+) \.\.\.\s*$", output, re.M))
                    missing = [
                        name for name in wants if name not in statuses and name not in skipped_names
                    ]
                    if statuses or running:
                        for name in missing:
                            if name in running:
                                statuses[name] = "timed out"
                        rest = [name for name in missing if name not in running]
                        statuses.update(rerun_missing(root, target, rest, timeout, log_dir))
                        rerun_errors, _ = guarded.status_errors(target, statuses, wants, skipped)
                        errors.extend(rerun_errors)
                        guarded.cleanup_target(root, target)
                        continue
                elif returncode != 0:
                    statuses = guarded.parse_results(output)
                    missing = [
                        name for name in wants if name not in statuses and name not in skipped_names
                    ]
                    if missing and statuses:
                        statuses.update(rerun_missing(root, target, missing, timeout, log_dir))
                        rerun_errors, _ = guarded.status_errors(target, statuses, wants, skipped)
                        errors.extend(rerun_errors)
                        if not rerun_errors:
                            errors.append(f"{target}: cargo test exited {returncode}")
                        guarded.cleanup_target(root, target)
                        continue
                    errors.append(f"{target}: cargo test exited {returncode}")
                errors.extend(verify_target(target, output, wants, skipped))
                guarded.cleanup_target(root, target)
    elapsed = time.monotonic() - started
    gib = 1024 ** 3
    baseline_used = disk.baseline_used / gib
    peak_used = disk.peak_used / gib
    peak_delta = (disk.peak_used - disk.baseline_used) / gib
    min_free = disk.min_free / gib
    failed_targets = {error.split(":", 1)[0].split("::", 1)[0] for error in errors}
    passed = 0 if build_failed else len(runnable) - len(failed_targets)
    print(f"macOS-only other suites: {passed}/{len(runnable)} targets without errors")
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
    ran = selected_expected - selected_skipped
    print(f"all {len(runnable)} targets passed; {ran} listed tests ran")
    return 0


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", default=str(ROOT))
    parser.add_argument("--timeout", type=int, default=240)
    parser.add_argument("--log-dir", default="")
    parser.add_argument("--shard", type=parse_shard, default=(1, 1))
    parser.add_argument("--list", action="store_true")
    args = parser.parse_args()
    root = Path(args.root).resolve()
    if args.list:
        files, targets, tests = discover(root)
        expected, skipped = expected_tests(tests, list(EXCLUDED_OTHER_TESTS))
        kinds = {}
        for path in files:
            kind = file_kind(path)
            kinds[kind] = kinds.get(kind, 0) + 1
        print(f"files: {len(files)} {kinds}")
        print(f"tests: {len(tests)} total, {sum(len(v) for v in expected.values())} expected, {len(skipped)} excluded")
        for key, issue, reason in exclusion_records(list(EXCLUDED_OTHER_TESTS)):
            print(f"EXCLUDED-OTHER {key} ({issue}: {reason})")
        for target in targets:
            names = [test["name"] for test in tests if test["target"] == target and test["mac_applicable"]]
            print(f"{target}: {len(names)}")
        return 0
    log_dir = Path(args.log_dir) if args.log_dir else None
    if log_dir:
        log_dir.mkdir(parents=True, exist_ok=True)
    shard, shards = args.shard
    return run_suite(root, None, args.timeout, log_dir, shard, shards)


if __name__ == "__main__":
    sys.exit(main())
