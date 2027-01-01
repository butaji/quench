import importlib.util
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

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

    def test_quench_path_accepts_directory_or_executable(self):
        previous = Path.cwd()
        with tempfile.TemporaryDirectory() as temporary:
            try:
                os.chdir(temporary)
                Path("a-binary").touch()
                current = Path.cwd()
                self.assertEqual(rounder.quench_path(Path(".")), current / "quench")
                self.assertEqual(rounder.quench_path(Path("./a-binary")), current / "a-binary")
            finally:
                os.chdir(previous)

    def test_explicit_quench_path_skips_shared_build(self):
        name = "grid-copy"
        with tempfile.TemporaryDirectory() as temporary:
            executable = Path(temporary) / "quench"
            executable.touch()
            seen = []
            modes = rounder.MODES

            def commands(_, __, ___, runtime, build_runner=None):
                seen.append(runtime)
                return {mode: [[str(runtime), mode]] for mode in modes}

            with patch.object(rounder, "build", side_effect=AssertionError("unexpected build")), \
                 patch.object(rounder, "inventory", return_value={name: {"folder": "here", "steps": "1"}}), \
                 patch.object(rounder, "commands", side_effect=commands), \
                 patch.object(rounder, "timed", return_value=(0.0, "same")), \
                 patch.object(rounder, "per_step", return_value={mode: {} for mode in modes}), \
                 patch.object(sys, "argv", ["round.py", "--quench", str(executable), name]):
                rounder.main()
            self.assertEqual(seen, [executable])

    def test_nonpositive_rounds_are_rejected(self):
        result = subprocess.run(
            [sys.executable, str(root / "benches/round.py"), "--rounds", "0", "vector-growth-call"],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("--rounds must be positive", result.stderr)


if __name__ == "__main__":
    unittest.main()
