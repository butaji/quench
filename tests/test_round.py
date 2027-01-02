import importlib.util
import io
import json
import os
import shutil
import time
from concurrent.futures import ThreadPoolExecutor
from contextlib import redirect_stdout
from types import SimpleNamespace
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "benches"))
spec = importlib.util.spec_from_file_location("quench_round", root / "benches/round.py")
rounder = importlib.util.module_from_spec(spec)
spec.loader.exec_module(rounder)


sys.path.insert(0, str(root / "bench"))
import against


class PortableLanes(unittest.TestCase):
    def test_strict_order_requires_paired_support_on_all_measures(self):
        def row(n):
            return dict(startup_ns=n, setup_ns=200, full_ns=200+10*n, peak_kib=n)
        samples = {name: [row(101-i)] * 9 for i, name in enumerate(against.LANES)}
        scores = against.mode_order(samples, 20)
        self.assertEqual(len(scores), 6)
        self.assertTrue(all(v["status"] == "pass" and 1 < v["factor"] < 1.1 for v in scores.values()))
        samples["DEF"] = [row(101)] * 9
        self.assertEqual(against.mode_order(samples, 20)["DEF>NOJ.startup"]["status"], "tie")
        samples["DEF"] = [row(102)] * 9
        self.assertEqual(against.mode_order(samples, 20)["DEF>NOJ.memory"]["status"], "inversion")
        samples["DEF"] = [row(99)] * 7 + [row(102)] * 2
        self.assertEqual(against.mode_order(samples, 20)["DEF>NOJ.startup"]["status"], "inconclusive")
        samples["DEF"] = [dict(row(99), full_ns=200)] * 9
        self.assertEqual(against.mode_order(samples, 20)["AOT>DEF.throughput"]["status"], "unmeasurable")


    def test_argv_probes_verify_the_script_and_every_trip(self):
        source = Path("app with spaces.lua")
        args = SimpleNamespace(generator="portable", quench="quench", lua="lua",
                               lua55="lua55", luajit="jit", probe="probe",
                               trials=5, instant=False, verify_only=False)
        calls = []
        def check(*argv, want=None, probe=False):
            if argv[0] == args.lua:
                return str(argv[-1]).encode()
            self.assertEqual(want, str(argv[-1]).encode())
            calls.append(argv)
            return 110 if "lua55" in argv or "jit" in argv else 100
        with patch.object(against, "run", side_effect=check):
            for lane in ("NOJ", "DEF"):
                pair = against.commands(args, lane, source, {})
                against.measure(args, pair, source, 30)
        for command in (("quench", "--no-jit"), ("quench",), ("lua55",), ("jit",)):
            for n in ("0", "-1", "1", "4", "5", "6", "17", "30"):
                self.assertIn((*command, source, n), calls)
            self.assertIn(("probe", "ns", *command, source, "-1"), calls)
            self.assertIn(("probe", "rss", *command, source, "30"), calls)

    def test_partial_failure_keeps_independent_scores(self):
        args = SimpleNamespace(generator="portable", suite="apps", size="auto", complexity="auto",
                               pressure="auto", rounds=10, version="clang", engines={}, before=None,
                               lua="lua", quench="qc", lua55="lua55", luajit="jit", code=False,
                               instant=False, compact=False, staged=True, verify_only=False)
        def rows(n):
            return [dict(startup_ns=n, setup_ns=200, full_ns=200+10*n, peak_kib=n)] * 5
        case_image = Path("app")
        data = {"aot": rows(100), "clang": rows(110)}
        with tempfile.TemporaryDirectory() as tmp, patch.object(against.instant, "driver_hashes", return_value={}), \
             patch.object(against, "build", return_value={"aot": case_image}), patch.object(against, "measure",
             side_effect=[data, RuntimeError("mismatch"), data]):
            case = Path(tmp)
            self.assertFalse(against.compare(args, 0, case, 1))
            row = against.result(case)
            self.assertEqual(row["status"], "error")
            self.assertEqual(row["errors"], {"DEF": "mismatch"})
            self.assertEqual(len(row["metrics"]), 6)
            self.assertEqual(len(row["misses"]), 9)
            self.assertIn("DEF.startup", row["misses"])
            self.assertTrue(all(m["factor"] == 1.1 for m in row["metrics"].values()))
            path = case / "matrix.json"
            against.save_matrix(path, {0: dict(row, seed=0, size="XS", complexity="XS")})
            report = json.loads(path.read_text())
            self.assertEqual(report["passes"]["AOT.memory"], 1)
            self.assertEqual(report["passes"]["DEF.memory"], 0)
            self.assertEqual(report["outright_triples"], 0)


class PerformanceTargets(unittest.TestCase):
    def check(self, start=100, work=1000, rss=100, trials=5):
        def rows(s, w, r):
            return [dict(startup_ns=s, full_ns=s + (w[i] if isinstance(w, list) else w),
                         peak_kib=r) for i in range(trials)]
        return against.assess({"aot": rows(start, work, rss), "clang": rows(110, 1100, 110)}, 42)

    def test_all_boundaries_inclusive(self):
        result = self.check()
        self.assertEqual({k: v["ratio"] for k, v in result.items()},
                         {"startup": 10 / 11, "throughput": 1.1, "memory": 10 / 11})
        self.assertTrue(all(v["status"] == "pass" for v in result.values()))

    def test_factor_needs_paired_evidence_across_metrics(self):
        def row(cost):
            return dict(startup_ns=cost, setup_ns=500, full_ns=500 + cost * 10, peak_kib=cost)
        for successes, expected in [(8, "pass"), (7, "inconclusive")]:
            rows = [row(100)] * successes + [row(101)] * (9 - successes)
            result = against.assess({"aot": rows, "clang": [row(110)] * 9}, 42)
            self.assertTrue(all(m["pairs_met"] == successes and m["status"] == expected
                                and m["outright"] == "win" for m in result.values()))

    def test_each_miss_independent(self):
        for key, result in [("startup", self.check(start=101)), ("throughput", self.check(work=1001)),
                            ("memory", self.check(rss=101))]:
            self.assertEqual([k for k, v in result.items() if v["status"] == "miss"], [key])

    def test_outright_comparison_needs_paired_support(self):
        better = self.check(start=109, work=1099, rss=109)
        self.assertTrue(all(m["status"] == "miss" and m["outright"] == "win"
                            and m["pairs_won"] == 5 for m in better.values()))
        equal = self.check(start=110, work=1100, rss=110)
        self.assertTrue(all(m["outright"] == "tie" for m in equal.values()))
        worse = self.check(start=111, work=1101, rss=111)
        self.assertTrue(all(m["outright"] == "loss" and m["pairs_lost"] == 5 for m in worse.values()))
        split = self.check(work=[1099, 1099, 1099, 1101, 1101])["throughput"]
        self.assertEqual(split["outright"], "inconclusive")
        self.assertEqual((split["pairs_won"], split["pairs_lost"]), (3, 2))
        self.assertEqual(self.check(work=1)["throughput"]["outright"], "unmeasurable")

    def test_needs_five_pairs_and_eighty_percent(self):
        self.assertEqual(self.check(trials=4)["startup"]["status"], "inconclusive")
        self.assertEqual(self.check(work=[1000] * 4 + [1001])["throughput"]["status"], "pass")
        self.assertEqual(self.check(work=[1000] * 3 + [1001] * 2)["throughput"]["status"], "inconclusive")

    def test_setup_baseline_is_independent_of_launch(self):
        def rows(start, setup, work):
            return [dict(startup_ns=start, setup_ns=setup, full_ns=setup + work,
                         peak_kib=100) for _ in range(9)]
        data = {"aot": rows(60, 700, 500), "clang": rows(100, 300, 1000)}
        result = against.assess(data, 10)
        self.assertEqual(result["startup"]["ratio"], 0.6)
        self.assertEqual(result["throughput"]["ratio"], 2)
        data["aot"] = rows(60, 2100, 500)
        self.assertEqual(against.assess(data, 10)["throughput"]["status"], "unmeasurable")

    def test_noise_cannot_win(self):
        for work in [0, 1, -1, [50, 100, 150, 200, 250]]:
            self.assertEqual(self.check(work=work)["throughput"]["status"], "unmeasurable")
        self.assertEqual(self.check(rss=0)["memory"]["status"], "unmeasurable")


class MatrixReport(unittest.TestCase):
    @unittest.skipUnless(sys.platform.startswith("linux") and shutil.which(against.compiler()), "needs Clang")
    def test_staged_o3_matches_single_invocation(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            ir = root / "program.ll"
            ir.write_text("""define i32 @main(i32 %argc, ptr %argv) {
  %x = mul i32 %argc, 3
  %y = sub i32 %x, %argc
  ret i32 %y
}
""")
            args = SimpleNamespace(staged=False, clang=against.compiler())
            with patch.object(against, "deadline", time.monotonic() + 15, create=True):
                against.link(args, ir, root / "one")
                args.staged = True
                against.link(args, ir, root / "two")
            self.assertEqual((root / "one").read_bytes(), (root / "two").read_bytes())

    def test_report_distinguishes_source_coverage_from_execution(self):
        import lua_grammar
        rows = {}
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "matrix.json"
            for seed in (0, 1):
                source = against.lua_programs.program(seed, "apps", generator="v2")
                rows[seed] = dict(seed=seed, size="XS", complexity="XS", status="error",
                                  grammar=lua_grammar.coverage(source))
            against.save_matrix(path, rows)
            report = json.loads(path.read_text())
            self.assertEqual(report["win_factor"], 1.1)
            self.assertEqual(report["passes"], {"startup": 0, "throughput": 0, "memory": 0})
            self.assertIn("1.1× wins", path.with_suffix(".md").read_text())
            self.assertEqual(report["outright_triples"], 0)
            self.assertEqual(report["status"], {"error": 2})
            syntax = report["grammar"]["syntax"]
            self.assertEqual(set(syntax["hits"]), set().union(*(r["grammar"]["syntax"] for r in rows.values())))
            self.assertEqual(set(syntax["missing"]), lua_grammar.SYNTAX_KEYS - set(syntax["hits"]))

    def test_retry_restores_pressure(self):
        rows = [dict(seed=i, pressure=against.lua_pressure.profile(i)) for i in range(49)]
        self.assertEqual(against.saved_pressure(rows, "auto"), "auto")
        with self.assertRaises(ValueError):
            against.saved_pressure(rows, "HLL")
        for row in rows:
            row["pressure"] = against.lua_pressure.profile(row["seed"], "HLL")
        self.assertEqual(against.saved_pressure(rows, "auto"), "HLL")
        with self.assertRaises(ValueError):
            against.saved_pressure(rows, "HHH")

    def test_independent_failures_and_retry(self):
        def job(args, seeds, cpu, end):
            if args.retry and seeds[0] == 13:
                self.assertEqual(args.rounds, 10)
                self.assertEqual(args.command[-2:], ["--rounds", "10"])
            case = args.out / str(seeds[0])
            case.mkdir()
            if seeds[0] == 11:
                (case / "error.txt").write_text("wrong output")
            else:
                missed = seeds[0] == 13
                report = dict(passed=not missed, rounds=10, metrics={}, misses=["memory"] if missed else [])
                (case / "times.json").write_text(json.dumps(report))
            return 1, True, [case]

        with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(3) as pool:
            args = SimpleNamespace(out=Path(tmp), seed=8, retry=None, improve=False)
            with patch.object(against, "stream", job), redirect_stdout(io.StringIO()):
                self.assertEqual(against.matrix(args, pool, [0, 1, 2]), 1)
                path = args.out / "matrix.json"
                matrix = json.loads(path.read_text())
                self.assertEqual(matrix["status"], {"pass": 47, "miss": 1, "error": 1})
                self.assertEqual(matrix["misses"], {"startup": [], "throughput": [], "memory": [13]})
                rows = matrix["cases"]
                self.assertEqual(len(rows), 49)
                self.assertEqual(rows[3]["status"], "error")
                self.assertEqual(rows[5]["misses"], ["memory"])
                self.assertEqual(rows[-1]["status"], "pass")
                args.retry = path
                args.out = Path(tmp)
                self.assertEqual(against.matrix(args, pool, [0, 1, 2]), 1)
                retried = json.loads((args.out / "matrix.json").read_text())["cases"]
                self.assertEqual([row["seed"] for row in retried], [11, 13])
                self.assertIn("13/replay.txt", (args.out / "matrix.md").read_text())


class RoundSamples(unittest.TestCase):
    def test_explicit_rounds_are_exact_for_steps_above_one(self):
        self.assertEqual(rounder.sample_rounds("aot", 1000, 2), 2)
        self.assertEqual(rounder.sample_rounds("aot", 1, 100) * 3, 300)

    def test_samples_reject_different_answers(self):
        jobs = {(mode, turns): 100 * turns for mode in ("C", "aot") for turns in (1, 3)}
        measured = {(mode, turns): ({}, "same") for mode in ("C", "aot") for turns in (1, 3)}
        rounder.verify_answers("probe", jobs, measured, ("C", "aot"))
        measured["aot", 3] = ({}, "different")
        with self.assertRaises(SystemExit):
            rounder.verify_answers("probe", jobs, measured, ("C", "aot"))

    def test_quench_path_accepts_directory_or_executable(self):
        previous = Path.cwd()
        with tempfile.TemporaryDirectory() as temporary:
            try:
                os.chdir(temporary)
                Path("a-binary").touch()
                current = Path.cwd()
                self.assertEqual(rounder.quench_path(Path(".")), current / "quench")
                self.assertEqual(rounder.quench_path(Path("./a-binary")), current / "a-binary")
            finally:
                os.chdir(previous)

    def test_explicit_quench_path_skips_shared_build(self):
        name = "grid-copy"
        with tempfile.TemporaryDirectory() as temporary:
            executable = Path(temporary) / "quench"
            executable.touch()
            seen = []
            modes = rounder.MODES

            def commands(_, __, ___, runtime, build_runner=None):
                seen.append(runtime)
                return {mode: [[str(runtime), mode]] for mode in modes}

            with patch.object(rounder, "build", side_effect=AssertionError("unexpected build")), \
                 patch.object(rounder, "inventory", return_value={name: {"folder": "here", "steps": "1"}}), \
                 patch.object(rounder, "commands", side_effect=commands), \
                 patch.object(rounder, "timed", return_value=(0.0, "same")), \
                 patch.object(rounder, "per_step", return_value={mode: {} for mode in modes}), \
                 patch.object(sys, "argv", ["round.py", "--quench", str(executable), name]):
                rounder.main()
            self.assertEqual(seen, [executable])

    def test_nonpositive_rounds_are_rejected(self):
        result = subprocess.run(
            [sys.executable, str(root / "benches/round.py"), "--rounds", "0", "vector-growth-call"],
            capture_output=True, text=True, check=False,
        )
        self.assertEqual(result.returncode, 2)
        self.assertIn("--rounds must be positive", result.stderr)


if __name__ == "__main__":
    unittest.main()
