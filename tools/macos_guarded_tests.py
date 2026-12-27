#!/usr/bin/env python3
import argparse
import os
import re
import signal
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GUARD = 'cfg!(target_os = "macos")'
GUARD_RETURN = re.compile(r'if\s*!\s*cfg!\s*\(\s*target_os\s*=\s*"macos"\s*\)')
GUARD_ENSURE = re.compile(r'ensure!\s*\(\s*cfg!\s*\(\s*target_os\s*=\s*"macos"\s*\)')
GUARD_MACRO = re.compile(r'skip_unless_macos!\s*\(')
TEST_FN = re.compile(r'(?P<attrs>(?:#\[[^\]]*\]\s*)*)fn\s+(?P<name>\w+)\s*\(')
FLOW_DEF = re.compile(r'^\s*\("([a-z0-9_]+)",', re.M)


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


def flows_source(root):
    return (root / "crates" / "app" / "tests" / "flows.rs").read_text()


def flow_names(root):
    source = flows_source(root)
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
            raise ValueError(f"skip is not a listed macOS test: {key}")
    return expected, skipped


def parse_results(output):
    statuses = {}
    for line in output.splitlines():
        match = re.match(r"^test (\S+) \.\.\. (ok|FAILED|ignored)", line)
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


def verify_target(target, output, expected, skipped, excluded=()):
    errors = []
    statuses = parse_results(output)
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
            errors.append(f"{target}::{name}: listed as skipped but reported {statuses[name]}")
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
    unknown = [name for name in excluded if name not in all_flows]
    for name in unknown:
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
    target_dir = Path(os.environ.get("CARGO_TARGET_DIR", root / "target"))
    for artifact in (target_dir / "debug" / "deps").glob(f"{target}-*"):
        artifact.unlink(missing_ok=True)
    return returncode, output, timed_out


def run_suite(root, skip, flows_exclude, timeout, log_dir):
    files, targets, tests = discover(root)
    expected, skipped = expected_tests(tests, skip)
    all_flows = flow_names(root)
    excluded = [part.strip() for part in flows_exclude.split(",") if part.strip()]
    guarded = [t for t in tests if t["guarded"]]
    occurrences, file_count = guard_counts(root)
    runnable_guarded = [t for t in guarded if t["mac_applicable"] and f"{t['target']}::{t['name']}" not in skipped]
    print(f"cfg guard occurrences: {occurrences} in {file_count} files under crates/*/tests")
    print(f"app test targets with a guard: {len(targets)}")
    print(f"guarded tests: {len(guarded)} ({len(runnable_guarded)} run, {len(guarded) - len(runnable_guarded)} ignored or tracked skip)")
    print(f"expected app tests: {sum(len(v) for v in expected.values())} before tracked skips")
    print(f"flows: {len(all_flows)} ({len(all_flows) - len(excluded)} expected to run)")
    if not files or not expected:
        print("::error::no macOS-guarded tests found")
        return 1
    errors = []
    for target in targets:
        returncode, output, timed_out = run_target(
            root, target, skip, flows_exclude, timeout, log_dir
        )
        if timed_out:
            errors.append(f"{target}: timed out after {timeout}s")
        if returncode != 0:
            errors.append(f"{target}: cargo test exited {returncode}")
        if target == "flows":
            errors.extend(verify_flows(output, all_flows, excluded))
        else:
            wants = expected.get(target, [])
            if not wants:
                errors.append(f"{target}: no listed macOS tests")
            errors.extend(verify_target(target, output, wants, skipped))
    failed_targets = {error.split(":", 1)[0].split("::", 1)[0] for error in errors}
    passed = len(targets) - len(failed_targets)
    print(f"macOS-guarded suites: {passed}/{len(targets)} targets without errors")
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
    parser.add_argument("--skip", action="append", default=[])
    parser.add_argument("--flows-exclude", default="")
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
        for target in targets:
            names = [t["name"] for t in tests if t["target"] == target and t["mac_applicable"]]
            print(f"{target}: {len(names)}")
        return 0
    log_dir = Path(args.log_dir) if args.log_dir else None
    if log_dir:
        log_dir.mkdir(parents=True, exist_ok=True)
    return run_suite(root, args.skip, args.flows_exclude, args.timeout, log_dir)


if __name__ == "__main__":
    sys.exit(main())
