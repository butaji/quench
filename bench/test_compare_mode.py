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
        args = argparse.Namespace(primitive=None, lua=None, js_full=False)
        compare.measure(["quench", "--no-jit"], "probe.js", args, None)
        self.assertEqual(mocked_run.call_args.args[0], ["quench", "--no-jit", "probe.js"])

    @patch("compare.run", return_value=("READY 1000\n[4,3,2]", 990, 4000))
    @patch("compare.subprocess.check_output", return_value=b"12.5")
    def test_full_score_uses_pinned_driver(self, score, run):
        args = argparse.Namespace(primitive=None, lua=None, js_full=True, jetstream="repo", js="example")
        row = compare.measure(["quench"], "full.js", args, None)
        self.assertEqual(row, dict(startup_ms=10, sampled_peak_KiB=4000, score=12.5, iterations_ms=[4, 3, 2]))
        score.assert_called_once_with(compare.jetstream_command(args, "score"), input=b"[4,3,2]", timeout=15)

    @patch("compare.run", return_value=("READY 1000\n[true]", 990, 4000))
    def test_invalid_timing_is_rejected(self, run):
        with self.assertRaises(ValueError):
            compare.measure(["quench"], "probe.js", argparse.Namespace(primitive=None, lua=None, js_full=False), None)


if __name__ == "__main__":
    unittest.main()
