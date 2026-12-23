import argparse
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parent))
import compare


class CompareModeTests(unittest.TestCase):
    def test_commands_include_no_jit_and_default_stays_compatible(self):
        defaults = compare.quench_engines("before", "after", "default")
        self.assertEqual(defaults, {"Before": ["before"], "After": ["after"]})
        modes = compare.quench_engines("before", "after", "both")
        self.assertEqual(modes["Before (default)"], ["before"])
        self.assertEqual(modes["Before (no-jit)"], ["before", "--no-jit"])
        self.assertEqual(modes["After (no-jit)"], ["after", "--no-jit"])

    @patch("compare.run", return_value=("READY 1000000\n[1]", 999, None))
    def test_js_measure_receives_no_jit_flag(self, mocked_run):
        args = argparse.Namespace(primitive=None, lua=None)
        compare.measure(["quench", "--no-jit"], "probe.js", args, None)
        self.assertEqual(mocked_run.call_args.args[0], ["quench", "--no-jit", "probe.js"])


if __name__ == "__main__":
    unittest.main()
