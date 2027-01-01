"""Build and verify the native Earley-Boyer reference used by the V8 board."""
import os
import subprocess
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
BUILD = ROOT / "benches/native/build-earley-boyer"
EXPECTED = b"EarleyBoyer 2\n"


class NativeEarleyTest(unittest.TestCase):
    def test_dynamic_and_static_outputs(self):
        with tempfile.TemporaryDirectory() as temporary:
            for static in (False, True):
                output = Path(temporary) / ("earley-static" if static else "earley-dynamic")
                environment = os.environ.copy()
                environment["STATIC"] = "1" if static else "0"
                subprocess.run([BUILD, output], cwd=ROOT, env=environment, check=True, timeout=55)
                self.assertEqual(subprocess.check_output([output, "0"], timeout=10), b"")
                self.assertEqual(subprocess.check_output([output, "1"], timeout=10), EXPECTED)


if __name__ == "__main__":
    unittest.main()
