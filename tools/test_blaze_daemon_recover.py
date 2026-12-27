import os
import subprocess
import tempfile
import time
import unittest

SCRIPT = os.path.join(os.path.dirname(__file__), "..", "scripts", "blaze-daemon-recover.sh")


class BlazeDaemonRecoverTests(unittest.TestCase):
    def setUp(self):
        self.dir = tempfile.TemporaryDirectory()
        self.home = self.dir.name
        os.makedirs(os.path.join(self.home, "v2", "profile"))
        self.locks = [
            os.path.join(self.home, "v2", "serve.lock"),
            os.path.join(self.home, "v2", "profile", "owner.lock"),
        ]

    def tearDown(self):
        self.dir.cleanup()

    def write_pid(self, pid):
        for lock in self.locks:
            with open(lock, "w") as file:
                file.write(f"{pid}\n")

    def run_script(self):
        return subprocess.run(
            ["sh", SCRIPT, self.home], capture_output=True, text=True
        )

    def test_removes_locks_of_dead_process_and_keeps_backups(self):
        self.write_pid(999999)
        result = self.run_script()
        self.assertEqual(result.returncode, 0, result.stderr)
        for lock in self.locks:
            self.assertFalse(os.path.exists(lock))
            backups = [
                name
                for name in os.listdir(os.path.dirname(lock))
                if name.startswith(os.path.basename(lock) + ".bak-")
            ]
            self.assertEqual(len(backups), 1)

    def test_refuses_live_process_and_leaves_locks(self):
        self.write_pid(os.getpid())
        result = self.run_script()
        self.assertEqual(result.returncode, 1)
        self.assertIn("alive", result.stderr)
        for lock in self.locks:
            self.assertTrue(os.path.exists(lock))

    def test_removes_locks_of_zombie_process(self):
        pid = os.fork()
        if pid == 0:
            os._exit(0)
        try:
            time.sleep(0.3)
            self.write_pid(pid)
            result = self.run_script()
            self.assertEqual(result.returncode, 0, result.stderr)
            for lock in self.locks:
                self.assertFalse(os.path.exists(lock))
        finally:
            os.waitpid(pid, 0)


if __name__ == "__main__":
    unittest.main()
