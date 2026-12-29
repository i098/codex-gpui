import pathlib
import subprocess
import unittest


SCRIPT = pathlib.Path(__file__).resolve().parent / "route1/app/linux/capture-all.sh"


class CaptureAllTests(unittest.TestCase):
    def test_shell_syntax(self) -> None:
        subprocess.run(["bash", "-n", str(SCRIPT)], check=True)

    def test_screenshot_runs_in_its_own_app_instance(self) -> None:
        output = subprocess.check_output(
            ["bash", str(SCRIPT), ".", "--list-jobs"], text=True
        )
        jobs = [line.split() for line in output.splitlines()]
        self.assertCountEqual(
            [job for job in jobs if "screenshot" in job[2:]],
            [
                [theme, size, "screenshot"]
                for theme in ("dark", "light")
                for size in ("1280x832", "1440x900")
            ],
        )


if __name__ == "__main__":
    unittest.main()
