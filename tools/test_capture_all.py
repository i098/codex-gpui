import pathlib
import re
import subprocess
import unittest


SCRIPT = pathlib.Path(__file__).resolve().parent / "route1/app/linux/capture-all.sh"


def parsed_jobs(text: str) -> list[list[str]]:
    main_match = re.search(r'^MAIN="([^"]+)"$', text, re.MULTILINE)
    main = main_match.group(1).split() if main_match else []
    jobs = []
    for line in text.splitlines():
        if "jobs+=(" not in line:
            continue
        for token in re.findall(r'"([^"]+)"', line):
            expanded = token.replace("$MAIN", " ".join(main)).split()
            jobs.append(expanded[2:])
    return jobs


class CaptureAllTests(unittest.TestCase):
    def test_shell_syntax(self) -> None:
        result = subprocess.run(["bash", "-n", str(SCRIPT)], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_screenshot_runs_in_its_own_app_instance(self) -> None:
        jobs = parsed_jobs(SCRIPT.read_text())
        self.assertTrue(any("screenshot" in job for job in jobs))
        for job in jobs:
            if "screenshot" in job:
                self.assertEqual(job, ["screenshot"])
                self.assertNotIn("composer", job)


if __name__ == "__main__":
    unittest.main()
