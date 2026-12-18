"""Gate the same fresh process sample against every rival."""
import csv
from pathlib import Path
import runpy
import tempfile
import unittest

BOARD = runpy.run_path(str(Path(__file__).resolve().parents[1] / "no-jit-board.py"))


class TimingGate(unittest.TestCase):
    def setUp(self):
        self.rows = []
        for guest, rival in [*BOARD["RIVALS"], ("wasm", "")]:
            self.rows.append(dict(primitive="counted_step", sha256="a" * 64, n=20000, runs=51,
                                  guest=guest, rival=rival, q_ms=1, rival_ms=2, speed_x=2,
                                  q_start_ms=3, rival_start_ms=4, startup_x=0.75,
                                  q_kib=300, rival_kib=400 if guest == "lua" else 1200,
                                  rss_x=0.75 if guest == "lua" else 0.25,
                                  screen="MET" if rival else "CHECKED"))

    def score(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "timing.csv"
            with path.open("w", newline="") as stream:
                writer = csv.DictWriter(stream, self.rows[0].keys())
                writer.writeheader()
                writer.writerows(self.rows)
            return BOARD["timing_scores"](path, "counted_step", "a" * 64, 20000, 51)[0]

    def test_every_limit_inclusive(self):
        self.assertEqual(self.score(), "PASS")
        self.rows[2].update(rival_kib=1199, rss_x=300 / 1199, screen="MISS")
        self.assertEqual(self.score(), "MISS")

    def test_ratios_must_follow_raw_values(self):
        self.rows[0]["rival_start_ms"] = 1
        with self.assertRaisesRegex(ValueError, "ratios disagree"):
            self.score()

    def test_cannot_choose_a_different_sample_per_rival(self):
        self.rows[1].update(q_ms=0.5, speed_x=4)
        with self.assertRaisesRegex(ValueError, "inconsistent"):
            self.score()

    def test_nonfinite_results_cannot_win(self):
        for key in ("speed", "startup", "rss"):
            row = dict(correct=True, speed=2, startup=0.75, rss=0.25)
            row[key] = float("nan")
            self.assertEqual(BOARD["standard"]({"Node": row}, ["Node"])[0], "MISS")
        self.rows[-1]["q_ms"] = float("inf")
        with self.assertRaisesRegex(ValueError, "invalid"):
            self.score()
