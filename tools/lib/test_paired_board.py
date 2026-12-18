"""The paired gate must retain every guest's evidence when it rejects a build."""
import csv
from pathlib import Path
import runpy
import sys
import tempfile
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, patch

with patch.object(sys, "path", sys.path.copy()):
    BOARD = runpy.run_path(str(Path(__file__).resolve().parents[1] / "primitive-board.py"))


class PairedGate(unittest.TestCase):
    def compare(self, rss, strict):
        image = Mock(path="quench", sha256="a" * 64)
        guests = [(name, (["quench"],), []) for name in ("lua", "js", "wasm")]
        base = [[1] * 6] * 3
        samples = [(base, [*base[:2], rss]), (base, base), (base, base)]
        paired = BOARD["paired_board"]
        with tempfile.TemporaryDirectory() as work, patch.dict(
            paired.__globals__, BenchmarkImage=Mock(return_value=image),
            workload=Mock(return_value=(10, [])), timing_guests=Mock(return_value=guests),
            timed_series=Mock(side_effect=samples),
        ):
            path = Path(work) / "scores.csv"
            opts = SimpleNamespace(baseline="other", no_jit_timing=False, runs=6,
                                   require_no_regression=strict, out=path)
            try:
                paired(opts, ["step"], {"step": (None, [])}, work, image)
            finally:
                with path.open() as results:
                    rows = list(csv.DictReader(results))
                self.assertEqual(len(rows), 9)
                self.assertEqual(rows[-1]["guest"], "wasm")

    def test_only_a_strictly_positive_slowdown_interval_fails(self):
        self.compare([1, 2, 2, 2, 2, 2], True)
        self.compare([2] * 6, False)
        with self.assertRaisesRegex(SystemExit, "step/lua/peak_kib"):
            self.compare([2] * 6, True)
