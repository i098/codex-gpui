import json
from pathlib import Path
import re
import unittest

import yaml

ROOT = Path(__file__).resolve().parent.parent
WORKFLOWS = ROOT / ".github" / "workflows"
RUNNERS = "./.github/workflows/runners.yml"
SETUP = "./.github/actions/setup-rust"
SETUP_FROM_MAIN = "i098/codex-gpui/.github/actions/setup-rust@main"
RUNS_ON = re.compile(r"^\$\{\{ fromJSON\(needs\.runners\.outputs\.([\w-]+)\) \}\}$")
BUILDS_RUST = re.compile(r"\b(cargo|blaze) (build|check|clippy|fmt|nextest|run|test)\b|tools/(bundle\.sh|package-|macos_guarded_tests\.py)")
INLINE_SETUP = re.compile(r"dtolnay/rust-toolchain|actions-rust-lang/|Swatinem/rust-cache|sh\.rustup\.rs|\brustup (show|toolchain|target|component|default)\b|sccache|build-essential")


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
        self.assertEqual(rust_jobs, 10)

    def test_no_job_repeats_the_shared_setup_inline(self):
        for file, workflow in workflows().items():
            for job_id, job in workflow["jobs"].items():
                for step in job.get("steps", []):
                    with self.subTest(workflow=file, job=job_id, step=step.get("name") or step.get("uses")):
                        self.assertNotRegex(step.get("uses", "") + "\n" + step.get("run", ""), INLINE_SETUP)


if __name__ == "__main__":
    unittest.main()
