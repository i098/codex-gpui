import json
from pathlib import Path
import re
import unittest

import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
SETUP_ACTION = ROOT / ".github" / "actions" / "setup-rust" / "action.yml"
RUNNERS = "./.github/workflows/runners.yml"
SETUP = "./.github/actions/setup-rust"
SETUP_FROM_MAIN = "i098/codex-gpui/.github/actions/setup-rust@main"
RUNS_ON = re.compile(r"^\$\{\{ fromJSON\(needs\.runners\.outputs\.([\w-]+)\) \}\}$")
BUILDS_RUST = re.compile(r"\b(cargo|blaze) (build|check|clippy|fmt|nextest|run|test)\b|tools/(bundle\.sh|package-|macos_guarded_tests\.py|macos_other_tests\.py)")
INLINE_SETUP = re.compile(
    r"dtolnay/rust-toolchain|actions-rust-lang/|Swatinem/rust-cache|sh\.rustup\.rs"
    r"|\brustup (show|toolchain|target|component|default)\b|sccache|build-essential"
    r"|/usr/local/lib/android|Android Studio\.app|/Library/Developer/CoreSimulator"
    r"|/opt/homebrew/bin.*GITHUB_PATH|xcrun --find metal"
)


def load(path):
    return yaml.safe_load(path.read_text())


def workflows():
    return {path.name: load(path) for path in sorted(WORKFLOWS.glob("*.yml")) if path.name != "runners.yml"}


def runner_names():
    runners = load(WORKFLOWS / "runners.yml")
    labels = runners["jobs"]["labels"]["outputs"]
    return {name: labels[name] for name in runners[True]["workflow_call"]["outputs"]}


class RunnerList(unittest.TestCase):
    def test_each_runner_name_is_json_labels(self):
        names = runner_names()
        self.assertTrue(names)
        for name, value in names.items():
            labels = json.loads(value)
            self.assertTrue(isinstance(labels, str) or all(isinstance(label, str) for label in labels), name)

    def test_every_job_reads_its_runner_from_the_list(self):
        names = runner_names()
        for file, workflow in workflows().items():
            for job_id, job in workflow["jobs"].items():
                with self.subTest(workflow=file, job=job_id):
                    if job.get("uses") == RUNNERS:
                        continue
                    match = RUNS_ON.match(str(job.get("runs-on")))
                    self.assertIsNotNone(match, f"runs-on is {job.get('runs-on')!r}, not a name from runners.yml")
                    self.assertIn(match.group(1), names)
                    needs = job.get("needs", [])
                    self.assertIn("runners", [needs] if isinstance(needs, str) else needs)
                    self.assertEqual(workflow["jobs"]["runners"].get("uses"), RUNNERS)


class SharedSetup(unittest.TestCase):
    def test_rust_jobs_call_the_shared_setup_before_they_build(self):
        rust_jobs = 0
        for file, workflow in workflows().items():
            for job_id, job in workflow["jobs"].items():
                steps = job.get("steps", [])
                builds = [i for i, step in enumerate(steps) if BUILDS_RUST.search(step.get("run", ""))]
                if not builds:
                    continue
                rust_jobs += 1
                with self.subTest(workflow=file, job=job_id):
                    setup = [i for i, step in enumerate(steps) if step.get("uses") in (SETUP, SETUP_FROM_MAIN)]
                    self.assertTrue(setup, "builds Rust without the shared setup")
                    self.assertLess(setup[0], builds[0])
        self.assertGreater(rust_jobs, 0, "no Rust-building jobs found")

    def test_no_job_repeats_the_shared_setup_inline(self):
        for file, workflow in workflows().items():
            for job_id, job in workflow["jobs"].items():
                for step in job.get("steps", []):
                    with self.subTest(workflow=file, job=job_id, step=step.get("name") or step.get("uses")):
                        self.assertNotRegex(step.get("uses", "") + "\n" + step.get("run", ""), INLINE_SETUP)

    def test_setup_action_owns_macos_setup_and_cache_key(self):
        action = load(SETUP_ACTION)
        self.assertEqual(action["inputs"]["rust-cache-key"]["default"], "")
        steps = action["runs"]["steps"]
        cache_steps = [step for step in steps if step.get("uses") == "Swatinem/rust-cache@v2"]
        self.assertEqual(len(cache_steps), 1)
        self.assertEqual(cache_steps[0].get("with", {}).get("shared-key"), "${{ inputs.rust-cache-key }}")
        disk_steps = [
            step for step in steps
            if "/Applications/Xcode*.app" in step.get("run", "") and "/Library/Developer/CoreSimulator" in step.get("run", "")
        ]
        self.assertEqual(len(disk_steps), 1)
        self.assertEqual(disk_steps[0].get("if"), "runner.os == 'macOS' && runner.environment == 'github-hosted'")
        brew_steps = [
            step for step in steps
            if "/opt/homebrew/bin" in step.get("run", "") and "GITHUB_PATH" in step.get("run", "")
        ]
        self.assertEqual(len(brew_steps), 1)
        self.assertEqual(brew_steps[0].get("if"), "runner.os == 'macOS'")
        metal_steps = [step for step in steps if "xcrun --find metal" in step.get("run", "")]
        self.assertEqual(len(metal_steps), 1)
        self.assertEqual(metal_steps[0].get("if"), "runner.os == 'macOS'")
        macos_setup = [
            step for step in load(WORKFLOWS / "ci.yml")["jobs"]["macos"]["steps"]
            if step.get("uses") == SETUP
        ]
        self.assertEqual(len(macos_setup), 1)
        self.assertIs(macos_setup[0].get("with", {}).get("rust-cache"), True)
        self.assertEqual(macos_setup[0].get("with", {}).get("rust-cache-key"), "macos")


def unwrap_expr(value):
    text = str(value).strip()
    if text.startswith("${{") and text.endswith("}}"):
        return text[3:-2].strip()
    return text


def eval_expr(expr, event_name, code, draft, changes_result, extra=None):
    tokens = {
        "github.event_name": repr(event_name),
        "github.event.pull_request.draft": repr(draft),
        "needs.changes.outputs.code": repr("true" if code else "false"),
        "needs.changes.result": repr(changes_result),
    }
    if extra:
        tokens.update(extra)
    py_expr = unwrap_expr(expr)
    for src, dst in tokens.items():
        py_expr = py_expr.replace(src, dst)
    py_expr = py_expr.replace("&&", " and ").replace("||", " or ")
    py_expr = re.sub(r"!(?!=)", " not ", py_expr)
    return eval(py_expr, {"__builtins__": {}}, {})


def as_list(value):
    return [value] if isinstance(value, str) else list(value)


def alls_green_passes(results, allowed_skips):
    allowed = {item.strip() for item in allowed_skips.split(",") if item.strip()}
    for name, result in results.items():
        if result == "success":
            continue
        if result == "skipped" and name in allowed:
            continue
        return False
    return True


class PreBatchGate(unittest.TestCase):
    def test_rust_job_times_out_at_45_minutes(self):
        rust = load(WORKFLOWS / "ci.yml")["jobs"]["rust"]
        timeout = rust.get("timeout-minutes")
        self.assertIs(type(timeout), int)
        self.assertEqual(timeout, 45)

    def test_quick_runs_fmt_and_clippy_before_rust_and_windows(self):
        jobs = load(WORKFLOWS / "ci.yml")["jobs"]
        quick_runs = [step.get("run", "") for step in jobs["quick"]["steps"]]
        rust_runs = [step.get("run", "") for step in jobs["rust"]["steps"]]
        self.assertIn("cargo fmt --check", quick_runs)
        self.assertIn("cargo clippy --workspace --all-targets -- -D warnings", quick_runs)
        self.assertFalse(any("cargo clippy" in run for run in rust_runs))
        for job_id in ("rust", "windows"):
            self.assertIn("quick", as_list(jobs[job_id].get("needs", [])))

    def test_ci_ok_gating_holds_for_every_event_state(self):
        jobs = load(WORKFLOWS / "ci.yml")["jobs"]
        ci_ok_needs = as_list(jobs["ci-ok"]["needs"])
        self.assertTrue({"runners", "changes", "quick", "rust", "windows"}.issubset(ci_ok_needs))
        allowed_expr = jobs["ci-ok"]["steps"][0]["with"]["allowed-skips"]
        for event_name in ("push", "pull_request", "workflow_dispatch", "merge_group"):
            code_values = (True, False) if event_name == "pull_request" else (True,)
            draft_values = (True, False) if event_name == "pull_request" else (False,)
            for code in code_values:
                for draft in draft_values:
                    for changes_result in ("success", "failure"):
                        for quick_outcome in ("success", "failure", "cancelled"):
                            with self.subTest(
                                event=event_name,
                                code=code,
                                draft=draft,
                                changes=changes_result,
                                quick=quick_outcome,
                            ):
                                results = {"runners": "success", "changes": changes_result}
                                quick_runs = changes_result == "success" and bool(
                                    eval_expr(jobs["quick"]["if"], event_name, code, draft, changes_result)
                                )
                                results["quick"] = quick_outcome if quick_runs else "skipped"
                                for job_id in ("rust", "windows"):
                                    deps = as_list(jobs[job_id].get("needs", []))
                                    deps_ok = all(results.get(dep) == "success" for dep in deps)
                                    runs = deps_ok and bool(
                                        eval_expr(jobs[job_id]["if"], event_name, code, draft, changes_result)
                                    )
                                    results[job_id] = "success" if runs else "skipped"
                                allowed = eval_expr(allowed_expr, event_name, code, draft, changes_result)
                                allowed_set = {item.strip() for item in allowed.split(",") if item.strip()}
                                ok = alls_green_passes(results, allowed)
                                if changes_result != "success":
                                    self.assertFalse(ok)
                                elif not code:
                                    self.assertEqual(allowed_set, {"quick", "rust", "windows"})
                                    self.assertEqual(results["quick"], "skipped")
                                    self.assertEqual(results["rust"], "skipped")
                                    self.assertEqual(results["windows"], "skipped")
                                    self.assertTrue(ok)
                                elif draft:
                                    self.assertEqual(allowed_set, {"rust", "windows"})
                                    self.assertTrue(quick_runs)
                                    self.assertEqual(results["rust"], "skipped")
                                    self.assertEqual(results["windows"], "skipped")
                                    self.assertEqual(ok, quick_outcome == "success")
                                else:
                                    self.assertEqual(allowed_set, set())
                                    self.assertTrue(quick_runs)
                                    if quick_outcome == "success":
                                        self.assertEqual(results["rust"], "success")
                                        self.assertEqual(results["windows"], "success")
                                        self.assertTrue(ok)
                                    else:
                                        self.assertEqual(results["rust"], "skipped")
                                        self.assertEqual(results["windows"], "skipped")
                                        self.assertFalse(ok)


class MacosScheduleGate(unittest.TestCase):
    def test_macos_runs_only_on_schedule_and_macos_dispatch(self):
        ci = load(WORKFLOWS / "ci.yml")
        schedule = ci[True].get("schedule", [])
        self.assertEqual(schedule, [{"cron": "0 6 * * *"}])
        macos_input = ci[True]["workflow_dispatch"]["inputs"]["macos"]
        self.assertEqual(macos_input.get("type"), "boolean")
        self.assertIs(macos_input.get("default"), False)
        self.assertIs(macos_input.get("required", False), False)
        jobs = ci["jobs"]
        mac_jobs = ("macos", "macos-other-1", "macos-other-2", "macos-other-3")
        ci_ok_needs = as_list(jobs["ci-ok"]["needs"])
        for job_id in mac_jobs:
            self.assertNotIn(job_id, ci_ok_needs)
        for event_name in ("push", "pull_request", "merge_group", "workflow_dispatch", "schedule"):
            code_values = (True, False) if event_name == "pull_request" else (True,)
            draft_values = (True, False) if event_name == "pull_request" else (False,)
            macos_values = (None, False, True) if event_name == "workflow_dispatch" else (None, True)
            for code in code_values:
                for draft in draft_values:
                    for changes_result in ("success", "failure"):
                        for macos in macos_values:
                            on_schedule_or_dispatch = (
                                changes_result == "success"
                                and code
                                and (
                                    event_name == "schedule"
                                    or (event_name == "workflow_dispatch" and bool(macos))
                                )
                            )
                            macos_extra = {"inputs.macos": repr(macos)}
                            with self.subTest(
                                job="macos",
                                event=event_name,
                                code=code,
                                draft=draft,
                                changes=changes_result,
                                macos=macos,
                            ):
                                runs = changes_result == "success" and bool(
                                    eval_expr(
                                        jobs["macos"]["if"],
                                        event_name,
                                        code,
                                        draft,
                                        changes_result,
                                        macos_extra,
                                    )
                                )
                                self.assertEqual(runs, on_schedule_or_dispatch)
                            for job_id, prev in (
                                ("macos-other-1", "macos"),
                                ("macos-other-2", "macos-other-1"),
                                ("macos-other-3", "macos-other-2"),
                            ):
                                for prev_result in ("success", "failure", "skipped", "cancelled"):
                                    with self.subTest(
                                        job=job_id,
                                        event=event_name,
                                        code=code,
                                        draft=draft,
                                        changes=changes_result,
                                        macos=macos,
                                        prev=prev_result,
                                    ):
                                        extra = {
                                            "cancelled()": "False",
                                            f"needs.{prev}.result": repr(prev_result),
                                            "inputs.macos": repr(macos),
                                        }
                                        runs = changes_result == "success" and bool(
                                            eval_expr(jobs[job_id]["if"], event_name, code, draft, changes_result, extra)
                                        )
                                        expected = on_schedule_or_dispatch and prev_result in ("success", "failure")
                                        self.assertEqual(runs, expected)


class AppTestHarness(unittest.TestCase):
    def test_every_app_test_file_is_wired_into_app_tests(self):
        cargo_toml = (ROOT / "crates" / "app" / "Cargo.toml").read_text()
        self.assertIn("autotests = false", cargo_toml)
        self.assertIn('name = "app_tests"', cargo_toml)
        self.assertIn('name = "flows"', cargo_toml)
        self.assertIn('test-support = ["gpui/test-support", "gpui_platform/test-support"]', cargo_toml)
        tests_dir = ROOT / "crates" / "app" / "tests"
        on_disk = {p.name for p in tests_dir.glob("*.rs") if p.name not in ("flows.rs", "app_tests.rs")}
        harness = (tests_dir / "app_tests.rs").read_text()
        wired = set(re.findall(r'#\[path = "([^"]+\.rs)"\]\nmod (\w+);', harness))
        wired_files = {name for name, _ in wired}
        self.assertEqual(on_disk - wired_files, set(), "unwired app test files")
        self.assertEqual(wired_files - on_disk, set(), "missing wired app test files")
        for filename, mod_name in wired:
            self.assertEqual(filename, f"{mod_name}.rs")

    def test_rust_job_reuses_test_support_build_and_skips_batch_loop(self):
        steps = load(WORKFLOWS / "ci.yml")["jobs"]["rust"]["steps"]
        runs = "\n".join(step.get("run", "") for step in steps)
        self.assertIn("cargo nextest run --workspace --features app/test-support", runs)
        self.assertIn("cargo test --workspace --features app/test-support --doc", runs)
        self.assertIn("cargo build --locked -p app --features app/test-support", runs)
        self.assertNotIn("run_batch()", runs)


if __name__ == "__main__":
    unittest.main()
