"""Address accounting must include the last placed block, but never gaps."""
import importlib.util
import sys
import tempfile
import unittest
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "bench"))
sys.path.insert(0, str(ROOT / "benches"))
from qc_sources import JS_SOURCE, qc_sources, stage_js

SPEC = importlib.util.spec_from_file_location("quench_usual", ROOT / "benches/usual.py")
usual = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(usual)


class UsualTests(unittest.TestCase):
    def test_usual_file_is_a_dependency_of_both_source_sets(self):
        path = ROOT / "qc/quench/usual.txt"
        self.assertIn(path, qc_sources(ROOT))
        self.assertIn(path, qc_sources(ROOT, ("core", "mix", "qx")))

    def test_candidate_keeps_generated_frontend_without_importer(self):
        with tempfile.TemporaryDirectory() as room:
            root = Path(room)
            source = root / JS_SOURCE
            self.assertIn(source, qc_sources(root))
            self.assertNotIn(source, qc_sources(root, ("core", "mix", "qx")))
            empty = root / "empty"
            stage_js(root, empty)
            self.assertFalse((empty / JS_SOURCE).exists())
            source.parent.mkdir(parents=True)
            source.write_bytes(b"snapshot")
            (source.parent / "large-build").touch()
            trial = root / "trial"
            stage_js(root, trial)
            source.write_bytes(b"changed")
            self.assertEqual((trial / JS_SOURCE).read_bytes(), b"snapshot")
            self.assertFalse((trial / JS_SOURCE.parent / "large-build").exists())

    def test_placed_addresses_edges_and_gap(self):
        places = [(0x1000, 4, 10), (0x1008, 4, 11)]
        starts = [place[0] for place in places]
        addresses = [0x0FFF, 0x1000, 0x1003, 0x1004, 0x1007, 0x1008, 0x100B, 0x100C]
        self.assertEqual(
            list(usual.placed_addresses(addresses, starts, places)),
            [(0x1000, 10), (0x1003, 10), (0x1008, 11), (0x100B, 11)],
        )


if __name__ == "__main__":
    unittest.main()
