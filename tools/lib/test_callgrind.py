"""Regression tests for raw Callgrind symbol and call-count parsing."""
import collections
import tempfile
import unittest
from pathlib import Path

import callgrind


class RawCallgrindTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.root = Path(self.temp.name)

    def dump(self, name, text):
        path = self.root / name
        path.write_text(text)
        return str(path)

    def test_counts_distinguish_callee_calls_from_self_cost(self):
        path = self.dump("profile", """events: Ir
fl=(1) source.c
fn=(1) owner
1 11
cfn=(2) batch
calls=3 0
1 30
fn=(2)
1 22
cfn=(3) member
calls=198 0
1 1980
fn=(3)
1 33
""")
        self.assertEqual(callgrind.raw_call_counts([path]), collections.Counter({"batch": 3, "member": 198}))
        self.assertEqual(callgrind.raw_self_costs([path]), collections.Counter({"owner": 11, "batch": 22, "member": 33}))

    def test_symbol_ids_are_reused_and_resolved_across_files(self):
        first = self.dump("first", """events: Ir
fn=(7) alpha
1 4
cfn=(8) beta
calls=2 0
1 8
fn=(8)
1 5
""")
        second = self.dump("second", """events: Ir
fn=(7) gamma
1 6
cfn=(8) delta
calls=3 0
1 9
fn=(8)
1 7
""")
        self.assertEqual(callgrind.raw_call_counts([first, second]), collections.Counter({"beta": 2, "delta": 3}))
        self.assertEqual(callgrind.raw_self_costs([first, second]), collections.Counter({"alpha": 4, "beta": 5, "gamma": 6, "delta": 7}))

    def test_uncompressed_names_and_no_calls(self):
        path = self.dump("plain", """events: Ir
fn=standalone
1 12
cfn=callee
calls=4 0
1 20
fn=callee
1 8
""")
        self.assertEqual(callgrind.raw_call_counts([path]), collections.Counter({"callee": 4}))
        self.assertEqual(callgrind.raw_self_costs([path]), collections.Counter({"standalone": 12, "callee": 8}))

    def test_unknown_callee_id_raises(self):
        path = self.dump("unknown", """events: Ir
fn=(1) caller
cfn=(99)
calls=2 0
1 10
""")
        with self.assertRaises(callgrind.CallgrindError):
            callgrind.raw_call_counts([path])

    def test_calls_without_callee_raises(self):
        path = self.dump("missing", """events: Ir
fn=(1) caller
calls=2 0
1 10
""")
        with self.assertRaises(callgrind.CallgrindError):
            callgrind.raw_call_counts([path])


    def test_one_callee_can_have_consecutive_calls_records(self):
        path = self.dump("consecutive", """events: Ir
fn=(1) owner
cfn=(2) callee
calls=3 0
1 20
calls=5 0
1 30
""")
        self.assertEqual(callgrind.raw_call_counts([path]), collections.Counter({"callee": 8}))

    def test_malformed_call_counts_raise(self):
        for payload in ("", "nope 0", "-1 0"):
            with self.subTest(payload=payload):
                path = self.dump("bad", f"""events: Ir
fn=(1) owner
cfn=(2) callee
calls={payload}
1 10
""")
                with self.assertRaises(callgrind.CallgrindError):
                    callgrind.raw_call_counts([path])

if __name__ == "__main__":
    unittest.main()
