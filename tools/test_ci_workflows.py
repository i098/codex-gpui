"""Checks that CI jobs share one runner list and one Rust setup step.

Each runner move used to edit every job's own `runs-on` and setup steps, and each move broke a job
that a copy missed. `.github/workflows/runners.yml` now holds the only runner labels and
`.github/actions/setup-rust` the only Rust setup, and these checks keep new jobs on them.
"""

import json
from pathlib import Path
import re
import unittest

import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
RUNNERS = "./.github/workflows/runners.yml"
SETUP = "./.github/actions/setup-rust"
# Jobs that check out a tag or a pull request head read the action from main, since that tree may predate it.
SETUP_FROM_MAIN = "i098/codex-gpui/.github/actions/setup-rust@main"
RUNS_ON = re.compile(r"^\$\{\{ fromJSON\(needs\.runners\.outputs\.([\w-]+)\) \}\}$")
# A job that runs one of these builds Rust, so it needs the shared setup first.
BUILDS_RUST = re.compile(r"\bcargo (build|check|clippy|fmt|nextest|run|test)\b|tools/(bundle\.sh|package-)")
# Setup that belongs only in the shared action.
INLINE_SETUP = re.compile(r"dtolnay/rust-toolchain|actions-rust-lang/|Swatinem/rust-cache|sh\.rustup\.rs|\brustup (show|toolchain|target|component|default)\b|sccache|build-essential")


def load(path):
    # PyYAML reads the bare key `on` as the boolean true.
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
        # ci (quick, rust, windows, macos), release (macos, windows, linux-x86_64), parity-mac, win-updater-e2e.
        self.assertEqual(rust_jobs, 9)

    def test_no_job_repeats_the_shared_setup_inline(self):
        for file, workflow in workflows().items():
            for job_id, job in workflow["jobs"].items():
                for step in job.get("steps", []):
                    with self.subTest(workflow=file, job=job_id, step=step.get("name") or step.get("uses")):
                        self.assertNotRegex(step.get("uses", "") + "\n" + step.get("run", ""), INLINE_SETUP)


if __name__ == "__main__":
    unittest.main()
