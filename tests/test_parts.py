import importlib.util
import sys
import unittest
from pathlib import Path
from unittest.mock import patch


ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benches"))
SPEC = importlib.util.spec_from_file_location("parts", ROOT / "benches/parts.py")
parts = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(parts)


class PartsTests(unittest.TestCase):
    def test_shared_sizes_and_outputs(self):
        commands = [(["quench"], 10), (["gcc"], 10)]
        counts = iter(((10, "same\n"), (20, "same\n"), (90, "same\n"), (100, "same\n")))
        with patch.object(parts, "instructions", side_effect=lambda _: next(counts)):
            self.assertEqual(parts.slopes(commands, 1), [40.0, 40.0])

    def test_mismatched_output_is_rejected(self):
        commands = [(["quench"], 10), (["gcc"], 10)]
        answers = iter(((10, "same\n"), (20, "other\n")))
        with patch.object(parts, "instructions", side_effect=lambda _: next(answers)):
            with self.assertRaisesRegex(RuntimeError, "outputs differ at 1 rounds"):
                parts.slopes(commands, 1)

    def test_nonpositive_delta_is_rejected(self):
        commands = [(["quench"], 10), (["gcc"], 10)]
        counts = iter(((10, "same\n"), (20, "same\n"), (10, "same\n"), (20, "same\n")))
        with patch.object(parts, "instructions", side_effect=lambda _: next(counts)):
            with self.assertRaisesRegex(RuntimeError, "nonpositive instruction delta"):
                parts.slopes(commands, 1)


if __name__ == "__main__":
    unittest.main()
