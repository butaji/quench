"""Tests for the primitive board's Callgrind attribution."""
from pathlib import Path
import tempfile
import unittest

import jit_rows


class RowCosts(unittest.TestCase):
    def test_relocated_and_trimmed_rows(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            (root / "code-007.rows").write_text(
                "1\t12\t9\t-\t6\tMove Some(Site) None\n"
                "7\t15\t9\t0\t8\tJump None None\n")
            for base in (0x1000, 0xd2001000):
                log = f"QUENCH_JS_JIT_DUMP code-007 loop header=4 address={base:#x} bytes=16"
                rows = jit_rows.ranges(root, log)
                lines = [f"{base + i:#x} 0 {count}" for i, count in [(0, 1), (6, 2), (7, 4), (15, 8)]]
                result = jit_rows.costs(lines, rows, 15)
                self.assertEqual(result[jit_rows.UNMAPPED], 9)
                self.assertEqual(result["loop header=4", "9", "-", "6", "Move Some(Site) None"], 2)
                self.assertEqual(result["loop header=4", "9", "0", "8", "Jump None None"], 4)

    def test_handler_recursion_and_call_edges(self):
        lines = [jit_rows.HANDLER + "jump'2", "0x20 0 3", "calls=1 0x13 0", "0x20 0 42",
                 jit_rows.HANDLER + "jump", "0x21 0 7", "fn=other", "0x30 0 5"]
        self.assertEqual(jit_rows.costs(lines, [], 15), {
            ("lane_frame", "-", "-", "-", "jump"): 10, jit_rows.UNMAPPED: 5})
        with self.assertRaises(ValueError):
            jit_rows.costs(lines, [], 57)

    def test_reused_code_is_ambiguous(self):
        log = ("QUENCH_JS_JIT_DUMP code-000 loop header=4 address=0x1000 bytes=16\n"
               "QUENCH_JS_JIT_DUMP code-001 loop header=5 address=0x1008 bytes=8")
        with tempfile.TemporaryDirectory() as directory, self.assertRaises(ValueError):
            jit_rows.ranges(Path(directory), log)
