from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parent))
from aot_parts import placements, records


class LayoutTests(unittest.TestCase):
    def layout(self, raw, sealed, rows):
        shim = bytes(144)
        return list(placements(shim + raw, shim + sealed, rows))

    def test_removed_middle_and_relocated_word(self):
        self.assertEqual(self.layout(b"abcd....gone....12345678tail", b"abcd....87654321tail",
                                     [(144, 4, []), (152, 4, []), (160, 12, [1])]),
                         [([144], False), ([], True), ([152], False)])

    def test_repeated_body_requires_complete_layout(self):
        rows = [(144, 4, []), (152, 4, [])]
        self.assertEqual(self.layout(b"same....same", b"same", rows), [([144], True)] * 2)
        self.assertEqual(self.layout(b"same....same", b"same....same", rows),
                         [([144], False), ([152], False)])

    def test_bad_map_or_nonrelocated_mismatch(self):
        with self.assertRaises(ValueError):
            list(records(b"\x90\x01\x04\x01\x80"))
        with self.assertRaises(ValueError):
            self.layout(b"abcd", b"abce", [(144, 4, [])])
        with self.assertRaises(ValueError):
            self.layout(b"abcd", b"abcd", [(144, 4, [1])])


if __name__ == "__main__":
    unittest.main()
