"""Exact boundaries and counterexamples for program-specific budgets."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bench"))
from budgets import overrun, peak_events
from goals import Gap, choices, performance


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
        self.assertIn("(- 1 saved)", definitions[2])

    def test_replacement(self):
        definitions = []
        overrun("rows", 15, 4, [(5, "a"), (2, "b"), (8, "c")], definitions, "p")
        self.assertTrue(definitions[-2].endswith("c a"))
        self.assertEqual(definitions[-1], "(def (p-rows-replacement size) (max 0 (- size 3)))")

    def test_all_oversized_events(self):
        definitions = []
        peak_events(definitions, "p", "peak-rows", 4, [6, 5, 9])
        self.assertEqual(definitions[::2], ["(def (p-event-1-peak-rows saved) (max 0 (- 1 saved)))",
                                       "(def (p-event-3-peak-rows saved) (max 0 (- 4 saved)))"])

    def test_search(self):
        definitions = ['(use "core/write.qc")']
        # The first alternative closes time but breaks memory. The second
        # improves time and keeps memory within bounds. Neither solves both.
        trials = []
        for metric, samples in [("run-ns", [15, 10, 13]), ("rss-bytes", [8, 11, 9])]:
            bounds = [Gap(metric, value, 10) for value in samples]
            bounds[0].define(definitions, "p")
            trials.append(("p", bounds))
        with self.assertRaises(ValueError):
            choices([], "q", ["only"], trials)
        choices(definitions, "q", ["base", "fast", "balanced"], trials)
        definitions.append("""(def (main sp)
          (if (and (= (q-solution) -1) (= (q-progress) 2)
                   (= (p-run-ns-unit 12 1 3) 2) (= (p-run-ns-unit 5 0 1) 0)
                   (= (p-run-ns-unit 4 0 1) -1) (= (p-run-ns-unit 16 0 1) -1)
                   (= (p-run-ns-unit 8 0 0) -1) (= (p-rss-bytes-unit 0 0 1) 2)) 0 1))""")
        Path("target").mkdir(exist_ok=True)
        Path("target/goals.qc").write_text("\n".join(definitions))

    def test_body(self):
        self.assertIsNone(overrun("rows", 10, 8))
        one = overrun("rows", 13, 8, [(5, "a"), (8, "b")])
        self.assertIn("remove=3 largest=b@8 min-events=1 largest-limit=5", one)
        many = overrun("rows", 13, 3, [(5, "a"), (8, "b")])
        self.assertIn("min-events=2", many)
        self.assertNotIn("largest-limit", many)


if __name__ == "__main__":
    unittest.main()
