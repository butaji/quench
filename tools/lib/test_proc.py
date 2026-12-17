"""Regression tests for the board's independent time and memory samples."""
import os
from pathlib import Path
import runpy
import subprocess
import sys
import unittest
from unittest.mock import patch

import proc

TOOLS = Path(__file__).resolve().parents[1]


class ProcessTests(unittest.TestCase):
    @unittest.skipUnless(hasattr(os, "pidfd_open"), "requires Linux process descriptors")
    def test_exit_after_pipe_eof_never_needs_a_polling_sleep(self):
        command = [sys.executable, "-c", "import os,time; os.close(1); os.close(2); time.sleep(.05)"]
        with patch("subprocess.time.sleep", side_effect=AssertionError("sleep in parent")):
            self.assertEqual(proc.run(command, timeout=5).status, 0)

    def test_deadline_applies_after_pipe_eof(self):
        command = [sys.executable, "-c", "import os,time; os.close(1); os.close(2); time.sleep(5)"]
        with self.assertRaises(subprocess.TimeoutExpired):
            proc.run(command, timeout=.2)

    def test_status_and_both_streams(self):
        command = [sys.executable, "-c", "import sys; print('out'); sys.stderr.write('err'); sys.exit(9)"]
        result = proc.run(command, timeout=5)
        self.assertEqual((result.status, result.out, result.err), (9, "out\n", "err"))

    def test_pair_prepares_each_process_separately(self):
        calls = iter([(["time"], {"run": "a"}), (["rss"], {"run": "b"})])
        with patch.object(proc, "run") as run:
            proc.sample_pair(lambda: next(calls))
        self.assertEqual([c.args[0] for c in run.call_args_list], [["time"], ["rss"]])
        self.assertEqual([c.kwargs["peak"] for c in run.call_args_list], [False, True])
        self.assertEqual([c.kwargs["env"]["run"] for c in run.call_args_list], ["a", "b"])


class BoardTests(unittest.TestCase):
    timed = proc.Done(0, "10", "", None, .002)
    traced = proc.Done(0, "20", "", 2048, .100)

    def test_js_score_and_wall_time_only_come_from_direct_execution(self):
        measure = runpy.run_path(str(TOOLS / "bench-board.py"))["measure"]
        with patch.dict(measure.__globals__, sample_pair=lambda _: (self.timed, self.traced)):
            self.assertEqual(measure([], int, {}, 1), (10, 2, .002, ""))

    def test_lua_rejects_wrong_output_from_either_process(self):
        board = runpy.run_path(str(TOOLS / "lua-board.py"))
        engine = board["Engine"]("", None, False, board["exact"]("10"))
        measure = board["measure"]
        for pair in [(self.timed, self.traced), (self.timed._replace(out="20"), self.traced._replace(out="10"))]:
            with patch.dict(measure.__globals__, sample_pair=lambda _: pair):
                self.assertFalse(measure(engine, 1)["ok"])
        with patch.dict(measure.__globals__, sample_pair=lambda _: (self.timed, self.traced._replace(out="10"))):
            result = measure(engine, 1)
            self.assertEqual((result["ms"], result["mb"]), (2, 2))


if __name__ == "__main__":
    unittest.main()
