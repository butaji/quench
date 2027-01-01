import importlib.util
from pathlib import Path
import subprocess
import sys
import unittest

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "benches"))
spec = importlib.util.spec_from_file_location("quench_round", root / "benches/round.py")
rounder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rounder)


class RoundSamples(unittest.TestCase):
    def test_explicit_rounds_are_exact_for_steps_above_one(self):
        self.assertEqual(rounder.sample_rounds("aot", 1000, 2), 2)
        self.assertEqual(rounder.sample_rounds("aot", 1, 100) * 3, 300)

    def test_samples_reject_different_answers(self):
        jobs = {(mode, turns): 100 * turns for mode in ("C", "aot") for turns in (1, 3)}
        measured = {(mode, turns): ({}, "same") for mode in ("C", "aot") for turns in (1, 3)}
        rounder.verify_answers("probe", jobs, measured, ("C", "aot"))
        measured["aot", 3] = ({}, "different")
        with self.assertRaises(SystemExit):
            rounder.verify_answers("probe", jobs, measured, ("C", "aot"))

    def test_nonpositive_rounds_are_rejected(self):
        result = subprocess.run(
            [sys.executable, str(root / "benches/round.py"), "--rounds", "0", "vector-growth-call"],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("--rounds must be positive", result.stderr)


if __name__ == "__main__":
    unittest.main()
