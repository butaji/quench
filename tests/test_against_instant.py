"""Exercise the instant scheduler without compiling benchmark applications."""

import json
from pathlib import Path
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "bench"))
import instant
import instant_fix


class FakeBenchmark:
    results = {}

    @staticmethod
    def stream(args, seeds, cpu, deadline):
        for seed in seeds:
            if seed == 1:
                time.sleep(0.05)
            case = args.out / str(seed)
            case.mkdir(parents=True, exist_ok=True)
            replay = [*args.command, "--seed", str(seed), "--count", "1"]
            (case / "replay.txt").write_text(" ".join(replay) + "\n")
            status = "miss" if seed == 0 else "pass"
            (case / "fake-result.json").write_text(json.dumps(
                {"status": status, "metrics": None, "misses": []}))

    @staticmethod
    def result(case):
        return json.loads((case / "fake-result.json").read_text())


class InstantScheduler(unittest.TestCase):
    def test_successor_replay_and_rejected_fix_progress_without_barrier(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            quench, printer = root / "quench", root / "printer"
            quench.write_text("driver")
            printer.write_text("printer")
            args = SimpleNamespace(
                out=root / "out", seed=0, generation=0, compact=False, instant=True,
                verify_only=False, resume=None, count=3, suite="apps", generator="v2",
                size="auto", complexity="auto", pressure="auto", trials=5,
                rounds=10, clang="clang", lua="lua5.4", quench=quench,
                printer=printer, before=None,
                command=["bench/against", "--quench", str(quench), "--printer", str(printer)],
            )
            FakeBenchmark.results = {}

            def rejected(_args, case, seed, _cpu, _deadline):
                time.sleep(0.2)
                (case / "fix.json").write_text('{"status":"unchanged"}\n')
                return {"status": "unchanged", "choice": {"trial": _args.trial}, "reason": "candidate rejected"}

            with patch.object(instant_fix, "compiler_base", return_value="base"), \
                 patch.object(instant_fix, "attempt", side_effect=rejected):
                status = instant.run(FakeBenchmark, args, [None, None], 3)

            self.assertEqual(status, 3)
            records = [json.loads(line) for line in (args.out / "events.jsonl").read_text().splitlines()]
            events = [(row["seed"], row["stage"]) for row in records]
            self.assertLess(events.index((0, "result")), events.index((0, "fix")))
            self.assertLess(events.index((1, "result")), events.index((2, "generate")))
            self.assertLess(events.index((2, "generate")), events.index((0, "fix-result")))
            self.assertLess(events.index((1, "result")), events.index((2, "generate")))
            self.assertEqual(json.loads((args.out / "summary.json").read_text()),
                             {"miss": 1, "fix-unchanged": 2, "pass": 2, "deferred": 1})
            self.assertEqual([row["trial"] for row in records if row["stage"] == "fix"], [1, 2])
            args.resume, args.seed, args.count = args.out, None, None
            with patch.object(instant_fix, "compiler_base", return_value="base"):
                self.assertEqual(instant.restore(args, None), [0])
            self.assertEqual(args.count, 1)
            replay = (args.out / "0" / "replay.txt").read_text()
            self.assertIn("--seed 0 --count 1", replay)
            self.assertIn("candidate rejected", (args.out / "0" / "fix.json").read_text())


if __name__ == "__main__":
    unittest.main()
