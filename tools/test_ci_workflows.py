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
BUILDS_RUST = re.compile(r"\b(cargo|blaze) (build|check|clippy|fmt|nextest|run|test)\b|tools/(bundle\.sh|package-|macos_guarded_tests\.py)")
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


if __name__ == "__main__":
    unittest.main()
