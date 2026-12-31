"""Exact boundaries and counterexamples for program-specific budgets."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bench"))
from budgets import overrun
from goals import performance


class Goals(unittest.TestCase):
    def test_reference(self):
        for suite, mode, rss in [("js", "default", 2), ("js", "no-jit", 2),
                                 ("js", "aot", 6), ("lua", "default", 6)]:
            gaps = performance(suite, mode, (3, 5, rss + 1), (4, 10, 8))
            self.assertEqual([g.excess for g in gaps], [0, 0, 1024])

    def test_signed_saving(self):
        definitions = []
        gaps = performance("lua", "default", (1, 0.0000015, 1), (4, 0.000002, 4))
        self.assertTrue(gaps[0].define(definitions, "p"))
        self.assertFalse(gaps[1].define(definitions, "p"))
        self.assertIn("(- -2000000 saved)", definitions[0])
        self.assertIn("(- 1 saved)", definitions[1])

    def test_body(self):
        self.assertIsNone(overrun("rows", 10, 8))
        one = overrun("rows", 13, 8, [(5, "a"), (8, "b")])
        self.assertIn("remove=3 largest=b@8 min-events=1 largest-limit=5", one)
        many = overrun("rows", 13, 3, [(5, "a"), (8, "b")])
        self.assertIn("min-events=2", many)
        self.assertNotIn("largest-limit", many)


if __name__ == "__main__":
    unittest.main()
