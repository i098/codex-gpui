import json
import os
from pathlib import Path
import shutil
import stat
import subprocess
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parent.parent / "scripts" / "cve-watch.sh"

PR_1778_BODY = (
    "Found by the hourly osv-scanner run on Cargo.lock. Advisories fixed by this change:\n\n"
    "| Crate | From | To | Advisory |\n"
    "| --- | --- | --- | --- |\n"
    "| ecdsa | 0.17.0 | 0.17.1 | RUSTSEC-2026-0675 |\n"
)

PR_1822_BODY = (
    "Found by the hourly osv-scanner run on Cargo.lock. Advisories fixed by this change:\n\n"
    "| Crate | From | To | Advisory |\n"
    "| --- | --- | --- | --- |\n"
    "| zbus | 5.19.0 | 5.19.1 | RUSTSEC-2026-0724 |\n"
)

PR_MIXED_BODY = (
    "Found by the hourly osv-scanner run on Cargo.lock. Advisories fixed by this change:\n\n"
    "| Crate | From | To | Advisory |\n"
    "| --- | --- | --- | --- |\n"
    "| ecdsa | 0.17.0 | 0.17.1 | RUSTSEC-2026-0675 |\n"
    "| zbus | 5.19.0 | 5.19.1 | RUSTSEC-2026-0724 |\n"
)

PR_CUSTOM_BODY = "Manual hold note without an advisory table.\n"


def make_report(items: list[tuple[str, str, str, str]]) -> dict:
    packages = []
    for name, cur, fixed, adv_id in items:
        packages.append(
            {
                "package": {"name": name, "version": cur},
                "vulnerabilities": [
                    {
                        "id": adv_id,
                        "affected": [
                            {
                                "package": {"name": name},
                                "ranges": [{"events": [{"fixed": fixed}]}],
                            }
                        ],
                    }
                ],
            }
        )
    return {"results": [{"packages": packages}]} if packages else {"results": []}


def write_exec(path: Path, body: str) -> None:
    path.write_text(body)
    path.chmod(path.stat().st_mode | stat.S_IXUSR)


class CveWatchHarness:
    def __init__(self, tmp: Path, report: dict, open_prs: list[dict], osv_rc: int | None = None):
        self.tmp = tmp
        self.repo = tmp / "repo"
        self.remote = tmp / "remote.git"
        self.bin = tmp / "bin"
        self.log = tmp / "calls.jsonl"
        self.report_file = tmp / "report.json"
        self.prs_file = tmp / "prs.json"
        self.bin.mkdir()
        self.report_file.write_text(json.dumps(report))
        self.prs_file.write_text(json.dumps(open_prs))
        self.log.write_text("")
        if osv_rc is None:
            osv_rc = 1 if report.get("results") else 0
        self.setup_git()
        self.setup_stubs(osv_rc)

    def setup_git(self) -> None:
        subprocess.run(["git", "init", "-q", "--bare", str(self.remote)], check=True)
        subprocess.run(["git", "init", "-q", "-b", "main", str(self.repo)], check=True)
        (self.repo / "scripts").mkdir()
        script_dst = self.repo / "scripts" / "cve-watch.sh"
        shutil.copy2(SCRIPT, script_dst)
        (self.repo / "Cargo.lock").write_text("initial\n")
        env = {
            **os.environ,
            "GIT_AUTHOR_NAME": "Test",
            "GIT_AUTHOR_EMAIL": "test@example.com",
            "GIT_COMMITTER_NAME": "Test",
            "GIT_COMMITTER_EMAIL": "test@example.com",
        }
        subprocess.run(["git", "-C", str(self.repo), "add", "Cargo.lock", "scripts/cve-watch.sh"], check=True)
        subprocess.run(["git", "-C", str(self.repo), "commit", "-q", "-m", "init"], check=True, env=env)
        subprocess.run(["git", "-C", str(self.repo), "remote", "add", "origin", str(self.remote)], check=True)
        subprocess.run(["git", "-C", str(self.repo), "push", "-q", "origin", "main"], check=True)

    def setup_stubs(self, osv_rc: int) -> None:
        write_exec(
            self.bin / "osv-scanner",
            f"#!/usr/bin/env bash\ncat '{self.report_file}'\nexit {osv_rc}\n",
        )
        write_exec(
            self.bin / "cargo",
            f"""#!/usr/bin/env python3
import json, pathlib, sys
with open({str(self.log)!r}, "a") as fh:
    fh.write(json.dumps({{"tool": "cargo", "args": sys.argv[1:]}}) + "\\n")
lock = pathlib.Path("Cargo.lock")
lock.write_text(lock.read_text() + " ".join(sys.argv[1:]) + "\\n")
""",
        )
        write_exec(
            self.bin / "gh",
            f"""#!/usr/bin/env python3
import json, pathlib, sys
args = sys.argv[1:]
with open({str(self.log)!r}, "a") as fh:
    fh.write(json.dumps({{"tool": "gh", "args": args}}) + "\\n")
if args[:2] == ["pr", "list"]:
    print(pathlib.Path({str(self.prs_file)!r}).read_text())
""",
        )

    def run(self, dry_run: bool = False) -> subprocess.CompletedProcess:
        env = {
            **os.environ,
            "PATH": f"{self.bin}:{os.environ['PATH']}",
            "GH_TOKEN": "test-token",
        }
        if dry_run:
            env["DRY_RUN"] = "1"
        else:
            env.pop("DRY_RUN", None)
        return subprocess.run(
            ["bash", str(self.repo / "scripts" / "cve-watch.sh")],
            env=env,
            capture_output=True,
            text=True,
        )

    def calls(self) -> list[dict]:
        return [json.loads(line) for line in self.log.read_text().splitlines() if line]


class CveWatchTest(unittest.TestCase):
    def test_exhaustive_open_pr_and_report_matrix(self):
        pr_states = {
            "none": [],
            "stale": [{"number": 1778, "body": PR_1778_BODY}],
            "active": [{"number": 1822, "body": PR_1822_BODY}],
            "mixed": [{"number": 1800, "body": PR_MIXED_BODY}],
            "unparseable": [{"number": 1801, "body": PR_CUSTOM_BODY}],
        }
        report_states = {
            "none": [],
            "active": [("zbus", "5.19.0", "5.19.1", "RUSTSEC-2026-0724")],
            "both": [
                ("ecdsa", "0.17.0", "0.17.1", "RUSTSEC-2026-0675"),
                ("zbus", "5.19.0", "5.19.1", "RUSTSEC-2026-0724"),
            ],
            "other": [("openssl", "3.0.0", "3.0.1", "RUSTSEC-2026-9999")],
        }
        expected_closes = {
            ("stale", "none"),
            ("stale", "active"),
            ("stale", "other"),
            ("active", "none"),
            ("active", "other"),
            ("mixed", "none"),
            ("mixed", "other"),
        }
        for pr_name, open_prs in pr_states.items():
            for rep_name, items in report_states.items():
                with self.subTest(pr=pr_name, report=rep_name):
                    with tempfile.TemporaryDirectory() as tmp:
                        harness = CveWatchHarness(Path(tmp), make_report(items), open_prs)
                        result = harness.run()
                        self.assertEqual(result.returncode, 0, result.stderr)
                        gh_calls = [c["args"] for c in harness.calls() if c["tool"] == "gh"]
                        closes = [a for a in gh_calls if a[:2] == ["pr", "close"]]
                        creates = [a for a in gh_calls if a[:2] == ["pr", "create"]]
                        dispatches = [a for a in gh_calls if a[:2] == ["workflow", "run"]]
                        expected_close = (pr_name, rep_name) in expected_closes
                        kept_open = bool(open_prs) and not expected_close
                        expected_create = bool(items) and not kept_open
                        self.assertEqual(len(closes), 1 if expected_close else 0, gh_calls)
                        if expected_close:
                            self.assertEqual(closes[0][2], str(open_prs[0]["number"]))
                            self.assertIn("Cargo.lock no longer reports", closes[0][4])
                        self.assertEqual(len(creates), 1 if expected_create else 0, gh_calls)
                        self.assertEqual(len(dispatches), 1 if expected_create else 0, gh_calls)

    def test_closes_stale_pr_with_crlf_body_and_opens_replacement(self):
        crlf_body = PR_1778_BODY.replace("\n", "\r\n")
        report = make_report([("ecdsa", "0.17.1", "0.17.2", "RUSTSEC-2026-0675")])
        with tempfile.TemporaryDirectory() as tmp:
            harness = CveWatchHarness(Path(tmp), report, [{"number": 1778, "body": crlf_body}])
            result = harness.run()
            self.assertEqual(result.returncode, 0, result.stderr)
            gh_calls = [c["args"] for c in harness.calls() if c["tool"] == "gh"]
            self.assertTrue(any(a[:3] == ["pr", "close", "1778"] for a in gh_calls), gh_calls)
            self.assertTrue(any(a[:2] == ["pr", "create"] for a in gh_calls), gh_calls)

    def test_dry_run_skips_gh_and_mutations(self):
        report = make_report([("zbus", "5.19.0", "5.19.1", "RUSTSEC-2026-0724")])
        with tempfile.TemporaryDirectory() as tmp:
            harness = CveWatchHarness(Path(tmp), report, [{"number": 1778, "body": PR_1778_BODY}])
            result = harness.run(dry_run=True)
            self.assertEqual(result.returncode, 0, result.stderr)
            self.assertIn("zbus\t5.19.0\t5.19.1\tRUSTSEC-2026-0724", result.stdout)
            self.assertEqual(harness.calls(), [])

    def test_osv_scanner_error_stops_before_gh(self):
        with tempfile.TemporaryDirectory() as tmp:
            harness = CveWatchHarness(Path(tmp), make_report([]), [{"number": 1778, "body": PR_1778_BODY}], osv_rc=2)
            result = harness.run()
            self.assertEqual(result.returncode, 2)
            self.assertEqual(harness.calls(), [])


if __name__ == "__main__":
    unittest.main()
