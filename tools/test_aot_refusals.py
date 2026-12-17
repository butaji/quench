"""Tests for the standalone AOT refusal report helpers."""
import csv
import importlib.util
import io
import pathlib
import unittest
from unittest.mock import patch
import json
import subprocess


PATH = pathlib.Path(__file__).with_name("aot-refusals.py")
SPEC = importlib.util.spec_from_file_location("aot_refusals", PATH)
aot = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(aot)


def report(reason):
    return {"status": "refused", "residual": {"reason": reason}}


class RefusalTests(unittest.TestCase):
    def test_default_groups_and_write(self):
        grouped = aot.groups(report("function 1 (worker): pc 7 Call: dynamic target"))
        self.assertEqual(grouped, {("Call", "dynamic target"): ["f1 (worker)@7"]})
        output = io.StringIO()
        aot.write(grouped, None, output)
        self.assertEqual(next(csv.reader(io.StringIO(output.getvalue()))),
                         ["count", "delta", "operation", "reason", "locations", "previous_locations"])
        self.assertIn("f1 (worker)@7", output.getvalue())

    def test_write_changes_appeared_disappeared_and_moved(self):
        before = aot.groups(report(
            "function 1 (worker): pc 7 Call: old; "
            "function 2: pc 3 Load: gone; "
            "function 3: pc 4 Call: same"
        ))
        current = aot.groups(report(
            "function 1 (worker): pc 9 Call: new; "
            "function 3: pc 4 Call: same; "
            "function 4: pc 1 Store: arrived"
        ))
        output = io.StringIO()
        aot.write_changes(current, before, output)
        rows = list(csv.DictReader(io.StringIO(output.getvalue())))
        self.assertEqual(list(rows[0]), ["change", "function", "before", "after"])
        found = {(r["change"], r["function"], r["before"], r["after"]) for r in rows}
        self.assertEqual(found, {
            ("moved", "f1 (worker)", "pc 7 Call: old", "pc 9 Call: new"),
            ("disappeared", "f2", "pc 3 Load: gone", ""),
            ("appeared", "f4", "", "pc 1 Store: arrived"),
        })

    def test_same_count_swap_is_not_unchanged(self):
        before = aot.groups(report("function 1: pc 2 Call: old"))
        current = aot.groups(report("function 1: pc 8 Call: new"))
        output = io.StringIO()
        aot.write_changes(current, before, output)
        rows = list(csv.DictReader(io.StringIO(output.getvalue())))
        self.assertEqual(len(rows), 1)
        self.assertEqual(rows[0]["change"], "moved")

    def test_probe_accepts_refusals_but_rejects_fallback_and_crashes(self):
        def compiler(args, **kwargs):
            path = pathlib.Path(args[args.index("--report") + 1])
            path.write_text(json.dumps(data))
            return subprocess.CompletedProcess(args, code, "", "compiler failure")

        with patch.object(subprocess, "run", compiler):
            data, code = report("unsupported"), 1
            self.assertEqual(aot.probe("quench", "input.lua"), data)
            code = -1
            with self.assertRaisesRegex(ValueError, "compiler failure"):
                aot.probe("quench", "input.lua")
            data, code = {"status": "compiled", "residual": {"status": "image"},
                          "execution_mode": "residual", "engine_linked": True,
                          "bytecode_interpreter": False}, 0
            with self.assertRaisesRegex(ValueError, "residual image"):
                aot.probe("quench", "input.lua")
            data["engine_linked"] = False
            self.assertEqual(aot.probe("quench", "input.lua"), data)

    def test_program_refusal_and_compiled_image(self):
        before = aot.groups(report("unsupported program form"))
        current = aot.groups({"status": "compiled", "residual": {"status": "image"}})
        output = io.StringIO()
        aot.write_changes(current, before, output)
        rows = list(csv.DictReader(io.StringIO(output.getvalue())))
        self.assertEqual(rows, [{"change": "disappeared", "function": "entry",
                                 "before": "program: unsupported program form", "after": ""}])
        self.assertEqual(current, {})


if __name__ == "__main__":
    unittest.main()
