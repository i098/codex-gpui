import os
from pathlib import Path
import struct
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent


class AppImageIconTest(unittest.TestCase):
    # COG-284's accepted plan: the AppImage takes the 512 pixel picture, not the first one.
    def test_appimage_carries_the_512_pixel_icon(self):
        with tempfile.TemporaryDirectory() as directory:
            work = Path(directory)
            tool = work / "appimagetool"
            tool.write_text('#!/bin/sh\ncp "$1/codex-gpui.png" "$2"\n')
            tool.chmod(0o755)
            binary = work / "codex-gpui"
            binary.write_bytes(b"")
            out = work / "icon.png"
            env = dict(os.environ, PATH=f"{work}{os.pathsep}{os.environ['PATH']}")
            subprocess.run([ROOT / "tools/appimage.sh", binary, out], env=env, check=True)
            png = out.read_bytes()
            self.assertEqual(png[:8], b"\x89PNG\r\n\x1a\n")
            self.assertEqual(struct.unpack(">II", png[16:24]), (512, 512))


if __name__ == "__main__":
    unittest.main()
