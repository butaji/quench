"""What benches/improve.py says of a change has to be true: exact output, nothing remembered for other sources, and no time limit taken for a fault."""
import json
import math
import subprocess
import sys
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "benches"))
import improve

CHANGE = "rule x+0 => x"
DONE = subprocess.CompletedProcess([], 0, stdout="ok \n", stderr="Collected : 73\n")


class ImproveTests(unittest.TestCase):
    def setUp(self):
        room = tempfile.TemporaryDirectory()
        self.addCleanup(room.cleanup)
        self.room = Path(room.name)
        for name, value in ("WORK", self.room), ("DEADLINE", time.monotonic() + 30):
            self.replaced(name, value)

    def replaced(self, name, value):
        change = patch.object(improve, name, value)
        change.start()
        self.addCleanup(change.stop)

    def sources(self):
        """A root of its own, with one file of each sort that the numbers depend on."""
        self.replaced("root", self.room / "root")
        for name in "qc/a.qc", "benches/improve.py", "tests/proofs.qc", "bench/callgrind.py", "target/qx":
            (improve.root / name).parent.mkdir(parents=True)
            (improve.root / name).write_text("before")

    def test_a_proposal_is_one_line_and_changes_no_source(self):
        before = (ROOT / improve.RULES).read_text()
        lines = improve.proposed(CHANGE, "-25 all better").read_text().splitlines()
        self.assertEqual(lines[:2], [CHANGE, "-25 all better"])
        self.assertEqual([x for x in lines if x[0] in "+-" and x[:3] not in ("+++", "---")], ["-25 all better", "+x+0 => x"])
        self.assertEqual((ROOT / improve.RULES).read_text(), before)

    def test_output_is_exact(self):
        with patch.object(improve, "run_callgrind", return_value=DONE), patch.object(improve, "printed", return_value="ok \n"):
            self.assertEqual(improve.counted(["program"], "ok \n"), 73)
            with self.assertRaisesRegex(ValueError, "goes wrong"):
                improve.counted(["program"], "ok\n")

    def test_what_was_measured_holds_for_these_sources_only(self):
        self.sources()
        held = self.room / "base.json"
        held.write_text(json.dumps([{"p": 1}, {"bytes": 2}, improve.state()]))
        self.assertEqual(improve.based(held)[1:], ({"p": 1}, {"bytes": 2}))
        for changed in "qc/a.qc", "target/qx", "benches/improve.py":
            with self.subTest(changed), patch.object(improve.shutil, "rmtree", side_effect=InterruptedError):
                (improve.root / changed).write_text("after")
                with self.assertRaises(InterruptedError):       # begins anew
                    improve.based(held)
                (improve.root / changed).write_text("before")

    def test_a_change_that_builds_nothing_is_bad_and_says_why(self):
        with patch.object(improve, "built", side_effect=ValueError("no such\nrow")):
            self.assertEqual(improve.tried(CHANGE, {}, {}), (math.inf, False, "no such row", None))

    def test_optional_usual_file_invalidates_source_state(self):
        self.sources()
        root = improve.root
        before = improve.state()
        usual = root / "qc/quench/usual.txt"
        usual.parent.mkdir(parents=True, exist_ok=True)
        usual.write_text("a\n")
        created = improve.state()
        usual.write_text("b\n")
        changed = improve.state()
        usual.unlink()
        deleted = improve.state()
        self.assertEqual(before, deleted)
        self.assertNotEqual(before, created)
        self.assertNotEqual(created, changed)

    def test_generated_frontend_changes_compiler_state(self):
        self.sources()
        before = improve.state()
        frontend = improve.root / "target/js/full.qc"
        frontend.parent.mkdir()
        frontend.write_bytes(b"one")
        first = improve.state()
        frontend.write_bytes(b"two")
        self.assertNotEqual(first, improve.state())
        self.assertNotEqual(first, before)
        frontend.unlink()
        self.assertEqual(before, improve.state())

    def test_only_a_job_that_had_its_time_tells_something(self):
        late = subprocess.TimeoutExpired("qx", 1)
        with patch.object(improve.subprocess, "run", side_effect=late), patch.object(improve, "built", side_effect=lambda *_: improve.call(["qx"], ROOT, 20)):
            self.assertIn("more than 20 seconds", improve.tried(CHANGE, {}, {})[2])
            self.replaced("DEADLINE", time.monotonic() + 5)
            self.assertIsNone(improve.tried(CHANGE, {}, {}))    # comes again in the next run

    def test_no_job_gets_more_than_what_is_left(self):
        self.replaced("DEADLINE", time.monotonic() + 0.5)
        with patch.object(improve.subprocess, "run", return_value=DONE) as run:
            improve.call(["program"], ROOT)
        self.assertTrue(0 < run.call_args.kwargs["timeout"] < 0.5)

    def test_a_loss_in_one_place_is_not_paid_by_others(self):
        old = {"work": {"a": 1000, "b": 1000}, "memory": {"a": 100}, "bytes": {"a": 1000}}
        for bytes_now, work, good in (900, 1000, True), (900, 1020, False), (1000, 1000, True):
            score, allowed, _ = improve.compared({"work": {"a": work, "b": 1000}, "memory": {"a": 104}, "bytes": {"a": bytes_now}}, old)
            self.assertEqual(allowed, good)
        self.assertEqual(score, 0)                              # a page more or less is no news

    def test_the_programs_are_the_same_each_time(self):
        made = []
        for side in "ab":
            (self.room / side).mkdir()
            improve.probes.made(ROOT / "target/quench", self.room / side, 3)
            made.append([f.read_text() for f in sorted((self.room / side).iterdir())])
        self.assertEqual(len(made[0]), 3)
        self.assertEqual(*made)


if __name__ == "__main__":
    unittest.main()
