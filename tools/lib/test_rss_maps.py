"""First-touch attribution for the no-JIT memory diagnostic."""
import csv
import io
from pathlib import Path
import runpy
import sys
import unittest
from unittest.mock import patch

TOOLS = Path(__file__).resolve().parents[1]
with patch.object(sys, "path", [str(TOOLS), *sys.path]):
    RSS = runpy.run_path(str(TOOLS / "rss-maps.py"))
PAGE = RSS["PAGE"]


class FirstTouchTests(unittest.TestCase):
    def test_references_retain_first_pc_and_cross_page_boundaries(self):
        trace = [
            b"==123== Lackey\n",
            f"I  {PAGE - 1:x},2\n".encode(),
            f" M {3 * PAGE - 1:x},2\n".encode(),
            b"I  5,1\n",
            f" S {3 * PAGE:x},4\n".encode(),
        ]
        pc = PAGE - 1
        self.assertEqual(list(RSS["first_references"](trace).items()), [
            (0, (pc, "I", pc)), (1, (pc, "I", PAGE)),
            (2, (pc, "M", 3 * PAGE - 1)), (3, (pc, "M", 3 * PAGE)),
        ])

    def test_external_instruction_can_read_image_data(self):
        output = io.StringIO()
        write = RSS["write_first_touch"]
        pages = {1: (PAGE, "I", PAGE), 2: (PAGE, "L", PAGE * 2)}
        with patch.dict(write.__globals__, image_symbols=lambda _: lambda addr: "a,b"):
            write(csv.writer(output), "binary", {"r--p": {2}}, pages)
        row, = csv.DictReader(io.StringIO(output.getvalue()))
        self.assertEqual((row["instruction_symbol"], row["target_symbol"]), ("?", "a,b"))
        self.assertEqual((row["mapping"], row["page"]), ("r--p", hex(PAGE * 2)))

    def test_coverage_counts_distinct_offsets_and_only_image_pages(self):
        coverage = {0: 0, 1: 0}
        RSS["first_references"]([
            f"I  {PAGE - 1:x},3\n".encode(),
            f" L {PAGE:x},1\n".encode(),
            f" S {2 * PAGE:x},4\n".encode(),
        ], coverage)
        self.assertEqual(coverage, {0: 1 << (PAGE - 1), 1: 3})

    def test_same_page_can_hold_disjoint_instructions(self):
        x, y, z = ("r-xp", 1), ("r-xp", 2), ("r--p", 3)
        groups = RSS["page_groups"]({
            "lua": {x: 0b11, y: 0b11, z: 0b1},
            "js": {x: 0b10, y: 0b100},
            "wasm": {z: 0b1},
        })
        self.assertEqual(groups["r-xp", "lua+js"], {"pages": 2, "union": 5, "common": 1})
        self.assertEqual(groups["r--p", "lua+wasm"], {"pages": 1, "union": 1, "common": 1})

    def test_ambiguous_or_missing_case_labels_are_rejected(self):
        for args in (["lua"], ["lua", ":::", "lua"], ["lua", ":::", "js", ":::"],
                     ["lua+js", ":::", "wasm"], ["lua", ":::", ":::", "js"]):
            with self.subTest(args=args), self.assertRaises(SystemExit):
                RSS["cases"](args)
        self.assertEqual(RSS["cases"](["a", "-x", ":::", "b"]), {"a": ["-x"], "b": []})
