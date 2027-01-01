"""Exact boundaries and counterexamples for program-specific budgets."""
from pathlib import Path
import sys
import unittest
from tempfile import TemporaryDirectory
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bench"))
from budgets import BUILD, check_build, native_cost, BODY, EVENT, BudgetMiss, check, check_binary, check_costs, compare_costs, overrun, peak_events
from goals import Gap, choices, compare, performance, shared_reach
from kernels import blocks
from operations import limits, mac_check, mac_costs


class Goals(unittest.TestCase):
    def test_named_blocks(self):
        names = {}
        label = EVENT.pack(10, 42, 7, 0, 0) + b"text-in"
        body = EVENT.pack(5, 42, 4, 4, 0) + b"code"
        self.assertEqual(list(blocks(label + body, names)), [(42, b"code")])
        self.assertEqual(names, {42: "text-in"})
        self.assertEqual(list(blocks(label + body)), [(42, b"code")])
        for bad in (label[:-1], EVENT.pack(10, 42, 0, 0, 0)):
            with self.assertRaisesRegex(ValueError, "QC name"):
                list(blocks(bad))

    def test_printed_instructions(self):
        header = EVENT.pack(5, 3, 4, 12, 1)
        record = header + b"code"
        self.assertEqual(list(blocks(EVENT.pack(1, 9, 17, 0, 2) + record * 2)),
                         [(3, b"code"), (3, b"code")])
        for bad in (header[:-1], record[:-1], EVENT.pack(5, 3, 4, 2, 0) + b"code",
                    EVENT.pack(5, 3, 2, 4, 0) + b"xx"):
            with self.assertRaises(ValueError):
                list(blocks(bad))

    @patch("budgets.subprocess.run")
    def test_native_checksum(self, run):
        run.return_value.returncode = 0
        run.return_value.stdout = "8"
        run.return_value.stderr = "10  instructions retired\n20  maximum resident set size\n"
        self.assertEqual(native_cost(["kernel"], 1, "8"), [10, 20])
        with self.assertRaisesRegex(ValueError, "expected"):
            native_cost(["kernel"], 1, "9")

    @patch("budgets.subprocess.run")
    def test_build_counters(self, run):
        run.return_value.returncode = 0
        command = ["qx", "--costs", "target/lua.trace", "quench/mac.qc", "quench"]
        with patch.dict(BUILD, lua=(80, 40)), patch("builtins.print"):
            run.return_value.stderr = "100  instructions retired\n50  maximum resident set size\n"
            self.assertEqual(check_build(command, []), [])
            run.return_value.stderr = "51  maximum resident set size\n101  instructions retired\n"
            definitions = []
            self.assertEqual(len(check_build(command, definitions)), 2)
            for metric in ("instructions", "peak-rss-bytes"):
                self.assertIn(f"(def (build-lua-{metric} saved) (max 0 (- 1 saved)))", definitions)
            run.return_value.stderr = "100  instructions retired\n50  instructions retired\n"
            with self.assertRaises(ValueError):
                native_cost(command, 1)

    @patch("builtins.print")
    @patch("budgets.native_cost")
    def test_awfy_build_limits(self, cost, _):
        suite = Path(__file__).resolve().parents[1] / "bench/awfy/programs.txt"
        for line in suite.read_text().splitlines():
            name = line.split()[0] + "-aot"
            command = ["../quench", "--costs", f"../{name}.trace", "aot"]
            cost.return_value = [n * 5 // 4 for n in BUILD[name]]
            self.assertEqual(check_build(command, []), [])
            cost.return_value = [n + 1 for n in cost.return_value]
            definitions = []
            self.assertEqual(len(check_build(command, definitions)), 2)
            for metric in ("instructions", "peak-rss-bytes"):
                self.assertIn(f"(def (build-{name}-{metric} saved) (max 0 (- 1 saved)))", definitions)

    def test_native_operations(self):
        # 7 setup instructions plus 3 per batch, peak RSS in either launch.
        self.assertEqual(mac_costs((10, 80), (37, 64)), (27, 7, 80))
        self.assertEqual(mac_costs((10, 64), (38, 80)), (28, 7, 80))
        for bad in [(10, 80), (9, 80), (37, 0)]:
            with self.assertRaises(ValueError):
                mac_costs((10, 64), bad)

    @patch("operations.mac_spent", return_value=(10**9,) * 3)
    def test_native_overruns_fail_and_emit_facts(self, _):
        with TemporaryDirectory() as tmp:
            output = Path(tmp) / "limits.qc"
            with patch("builtins.print"), self.assertRaises(SystemExit) as failure:
                mac_check(output, [("quench", "default", "loop")])
            for metric in ("repeat-instructions", "setup-instructions", "peak-rss-bytes"):
                self.assertIn(metric, str(failure.exception))
                self.assertIn(f"(def (op-default-loop-{metric} saved)", output.read_text())

    @patch("operations.mac_spent")
    def test_aot_operation_limit(self, spent):
        with TemporaryDirectory() as tmp, patch("builtins.print"):
            output = Path(tmp) / "limits.qc"
            job = [("image", "aot", "loop")]
            table = Path(__file__).resolve().parents[1] / "bench/operations-mac.txt"
            limit = next(int(row.split()[6]) * 5 // 4 for row in table.read_text().splitlines()
                         if row.endswith(" loop"))
            spent.return_value = (limit, 1, 1)
            mac_check(output, job)
            spent.return_value = (limit + 1, 1, 1)
            with self.assertRaisesRegex(SystemExit, "repeat-instructions"):
                mac_check(output, job)

    def test_operation_costs(self):
        counts = (1902896, 2058896)
        value, gaps = limits("no-jit", "loop", 1, counts, counts)
        self.assertEqual(value, 39)
        self.assertEqual([g.excess for g in gaps], [104800, 0, 0, 0, 0])
        # Common work cancels from the slope. The raw launch must still fail.
        at = gaps[2].limit
        for extra in (0, 1):
            shifted = (at + extra, at + 156000 + extra)
            _, checked = limits("no-jit", "loop", 1, shifted, shifted)
            self.assertEqual(checked[:2], gaps[:2])
            self.assertEqual(checked[2].excess, extra)
        with self.assertRaises(ValueError):
            limits("no-jit", "loop", 1, counts[::-1], counts)

    def test_cheap_iterations_cannot_hide_setup(self):
        for extra in (0, 1):
            fixed = (1 << 22) + extra
            counts = (fixed + 1, fixed + 2)
            _, gaps = limits("no-jit", "loop", 1, counts, counts)
            self.assertEqual([g.excess for g in gaps], [0, 0, 0, 0, extra])

    def test_met_operation_stays_met(self):
        # The historic 0.8 cost of length would allow 1.3 after tolerance.
        loop = (1, 3_600_001)
        for extra in (0, 1):
            _, gaps = limits("default", "length", 4, (1, 4_400_001 + extra), loop)
            self.assertEqual(gaps[0].excess, extra)
            self.assertEqual(gaps[1].excess, extra)

    def test_operation_subtraction(self):
        loop = (8380290, 11980290)
        value, gaps = limits("default", "field read", 4, (9676882, 13076882), loop)
        self.assertLess(value, 0)
        self.assertTrue(all(g.actual >= 0 and not g.excess for g in gaps))
        value, gaps = limits("no-jit", "int +", 4, (10, 424010), (1, 156001))
        self.assertEqual(value, 16.8)
        self.assertEqual(gaps[0].excess, 130400)

    def test_reference(self):
        for suite, mode, rss in [("js", "default", 2), ("js", "no-jit", 2),
                                 ("js", "aot", 6), ("lua", "default", 6)]:
            gaps = performance(suite, mode, (3, 5, rss + 1), (4, 10, 8))
            self.assertEqual([g.excess for g in gaps], [0, 0, 1024])

    def test_startup_control(self):
        definitions = []
        with patch("builtins.print"):
            passed = compare("lua", "p", "aot", ["ref"], (3, 8, 8), [(4, 4, 8)],
                             definitions, startup_bytes=7000)
        self.assertEqual(passed, [True, False, False])
        self.assertIn("(def (p-aot-body-run-ns saved) (max 0 (- 3000000 saved)))", definitions)
        self.assertIn("(def (p-aot-init-run-ns saved) (max 0 (- 1000000 saved)))", definitions)
        self.assertIn("(def (p-aot-init-rss-bytes saved) (max 0 (- 856 saved)))", definitions)
        self.assertIn("(def (p-aot-rss-bytes saved) (max 0 (- 2048 saved)))", definitions)

    def test_inverted_medians(self):
        definitions = []
        with patch("builtins.print"):
            passed = compare("js", "p", "default", ["ref"], (4, 3, 1), [(4, 4, 4)], definitions)
        self.assertEqual(passed, [False, False, True])
        self.assertIn("(def (p-default-body-run-ns saved) (max 0 (- -2000000 saved)))", definitions)

    def test_signed_saving(self):
        definitions = []
        gaps = performance("lua", "default", (1, 0.0000015, 1), (4, 0.000002, 4))
        self.assertTrue(gaps[0].define(definitions, "p"))
        self.assertFalse(gaps[1].define(definitions, "p"))
        self.assertIn("(- -2000000 saved)", "\n".join(definitions))
        self.assertIn("(- 1 saved)", "\n".join(definitions))

    def test_replacement(self):
        definitions = []
        overrun("rows", 15, 4, [(5, "a"), (2, "b"), (8, "c")], definitions, "p")
        self.assertTrue(definitions[-2].endswith("c a"))
        self.assertEqual(definitions[-1], "(def (p-rows-replacement size) (max 0 (- size 3)))")

    def test_all_oversized_events(self):
        definitions = []
        peak_events(definitions, "p", "peak-rows", 4, [6, 5, 9])
        self.assertEqual([d for d in definitions if " saved)" in d], ["(def (p-event-1-peak-rows saved) (max 0 (- 1 saved)))",
                                       "(def (p-event-3-peak-rows saved) (max 0 (- 4 saved)))"])

    def test_search(self):
        definitions = ['(use "core/write.qc")']
        # The first alternative closes time but breaks memory. The second
        # improves time and keeps memory within bounds. Neither solves both.
        trials = []
        for metric, samples in [("run-ns", [15, 10, 13]), ("rss-bytes", [8, 11, 9])]:
            bounds = [Gap(metric, value, 10) for value in samples]
            bounds[0].define(definitions, "p")
            trials.append(("p", bounds))
        with self.assertRaises(ValueError):
            choices([], "q", ["only"], trials)
        shared_reach(definitions, "p", [bounds[0] for _, bounds in trials])
        choices(definitions, "q", ["base", "fast", "balanced"], trials)
        definitions.append("""(def (main sp)
          (if (and (= (q-solution) -1) (= (q-progress) 2)
                   (= (p-reach 3 2 0) 3) (= (p-reach 2 2 0) -1)
                   (= (p-reach 3 2 -1) -1) (= (p-reach 3 3 -1) 2)
                   (= (p-reach 3 2 3) -1) (= (p-reach 3 0 0) -1)
                   (= (p-run-ns-minimum 2 0 3) 3) (= (p-run-ns-minimum 2 0 2) -1)
                   (= (p-run-ns-minimum 2 1 3) 3) (= (p-run-ns-minimum 2 2 3) -1)
                   (= (p-run-ns-minimum 16 0 1) -1) (= (p-run-ns-minimum 0 0 4) -1)
                   (= (p-run-ns-minimum 3 0 9223372036854775807) 2)
                   (= (p-run-ns-minimum 1 -1 10) -1) (= (p-run-ns-minimum 1 0 -1) -1)
                   (= (p-rss-bytes-minimum 1 2 0) 0) (= (p-rss-bytes-minimum 1 3 1) 1)
                   (= (p-run-ns-unit 12 1 3) 2) (= (p-run-ns-unit 5 0 1) 0)
                   (= (p-run-ns-unit 4 0 1) -1) (= (p-run-ns-unit 16 0 1) -1)
                   (= (p-run-ns-unit 8 0 0) -1) (= (p-rss-bytes-unit 0 0 1) 2)) 0 1))""")
        Path("target").mkdir(exist_ok=True)
        Path("target/goals.qc").write_text("\n".join(definitions))

    @patch("budgets.platform.system", return_value="Darwin")
    @patch("budgets.platform.machine", return_value="arm64")
    def test_compiler_choices(self, machine, system):
        with TemporaryDirectory() as root, patch("builtins.print"):
            original = Path(root) / "bounce-default.trace"
            other = Path(root) / "candidate"
            other.mkdir()
            opened = EVENT.pack(2, 1, 10, 5, 3)
            printed = EVENT.pack(5, 1, 20, 24, 0)
            original.write_bytes(EVENT.pack(3, 1, 100000, 1, 1) + opened + printed)
            # Event order and count may change. A missing phase is invalid.
            alternative = other / original.name
            alternative.write_bytes(opened + EVENT.pack(3, 4, 1, 1, 1))
            with self.assertRaisesRegex(ValueError, "missing phases"):
                compare_costs([original], [other], [])
            alternative.write_bytes(alternative.read_bytes() + printed)
            definitions = []
            self.assertTrue(compare_costs([original], [other], definitions))
            self.assertTrue(any("bind-total-visits-left pick" in line and "1 99999" in line
                                for line in definitions))
            self.assertIn("compiler-progress", definitions[-1])
            # A passing original must not hide a candidate overrun.
            original.write_bytes(alternative.read_bytes())
            alternative.write_bytes(EVENT.pack(3, 1, 100000, 1, 1) + opened + printed)
            definitions = []
            misses = compare_costs([original], [other], definitions)
            self.assertEqual(len(misses), 1)
            self.assertIn(f"{alternative} bind peak-visits", misses[0])
            self.assertIn("compiler-progress", definitions[-1])

    @patch("budgets.platform.machine", return_value="arm64")
    @patch("builtins.print")
    def test_projection_split(self, output, machine):
        # Same total, same peak, one visit transferred between projections.
        def pair(delta):
            return b"".join(BODY.pack(i, mode, 10, visits, 1, 4)
                            for mode in (1, 0)
                            for i, visits in enumerate((60, 40 + delta * (2 * mode - 1))))

        with patch.dict("budgets.BASE", sample=(60, 160, 6, 1, 4, 1, 1, 4, 1)):
            check("sample", pair(0))
            for mode in (0, 1):
                definitions = []
                with self.assertRaisesRegex(ValueError, f"unhurried-{mode} 101 exceeds 100"):
                    check("sample", pair(2 * mode - 1), definitions)
                self.assertTrue(any(f"unhurried-{mode}-replacement" in d for d in definitions))

    @patch("budgets.platform.machine", return_value="arm64")
    @patch("builtins.print")
    def test_body_expansion(self, output, machine):
        def pair(source=1, visits=1630, rows=96, instructions=77):
            return b"".join(BODY.pack(0, mode, source, visits, rows, 4 * instructions)
                            for mode in (1, 0))

        check("bounce", pair())
        for metric, excess in [("row visits", dict(visits=1631)), ("residual rows", dict(rows=97)),
                               ("ARM64 instructions", dict(instructions=78))]:
            definitions = []
            with self.assertRaisesRegex(ValueError, metric + " #0 .*per-source"):
                check("bounce", pair(**excess), definitions)
            self.assertTrue(any("event-2-per-source" in d for d in definitions))
        with self.assertRaisesRegex(ValueError, "source rows"):
            check("bounce", pair(source=0))

    @patch("budgets.platform.system", return_value="Darwin")
    @patch("budgets.platform.machine", return_value="arm64")
    @patch("builtins.print")
    def test_distributed_cost(self, output, machine, system):
        # Every individual event fits. Only the combined cost crosses the limit.
        with TemporaryDirectory() as root:
            path = Path(root) / "bounce-default.trace"
            for slots, links, metric in [(303, 74, None), (304, 74, "total-registers"),
                                         (303, 75, "total-relocations")]:
                path.write_bytes(EVENT.pack(2, 1, 40, 350, slots) * 4 +
                                 EVENT.pack(3, 1, 40, 20, 8) +
                                 EVENT.pack(5, 1, 512, 648, links) * 5)
                if metric:
                    with self.assertRaisesRegex(ValueError, metric):
                        check_costs(path)
                else:
                    check_costs(path)

            path.write_bytes(EVENT.pack(11, 65535, 0, 0, 0))
            with self.assertRaisesRegex(ValueError, "names no missing fact"):
                check_costs(path)

            # The same block size can hide excess literal data. Limit is 690 bytes.
            path.write_bytes(EVENT.pack(2, 1, 40, 350, 303) +
                             EVENT.pack(3, 1, 40, 20, 8) +
                             EVENT.pack(5, 1, 508, 648, 74) * 5)
            with self.assertRaisesRegex(BudgetMiss, "total-data-bytes 700 exceeds 690"):
                check_costs(path)

            # Keep totals and all three original peaks fixed. Only data moves.
            def blocks(data):
                return (EVENT.pack(2, 1, 40, 350, 303) + EVENT.pack(3, 1, 40, 20, 8)
                        + EVENT.pack(5, 1, 800, 800, 0)
                        + EVENT.pack(5, 2, 648 - data, 648, 0)
                        + EVENT.pack(5, 3, 648 - (504 - data), 648, 0))

            path.write_bytes(blocks(252))
            check_costs(path)
            path.write_bytes(blocks(256))
            definitions = []
            with self.assertRaisesRegex(BudgetMiss, "peak-data-bytes 256 exceeds 255 .* at #2"):
                check_costs(path, definitions=definitions)
            self.assertTrue(any("print-event-2-peak-data-bytes" in d for d in definitions))

            # Moving work from the initial visit to a revisit changes no total.
            with patch.object(Path, "read_text", return_value="bounce-default facts 2 100 100 40 70 5 5 2"):
                path.write_bytes(EVENT.pack(4, 1, 50, 4, 4) * 2)
                check_costs(path)
                path.write_bytes(EVENT.pack(4, 1, 49, 4, 4) + EVENT.pack(4, 1, 51, 4, 4))
                with self.assertRaisesRegex(ValueError, "repeat-visits 51 exceeds 50"):
                    check_costs(path)

            # Same totals, repeat visits and heaviest function. Only walk count differs.
            with patch.object(Path, "read_text", return_value="bounce-default facts 4 100 60 40 40 5 5 2"):
                def trace(events):
                    return b"".join(EVENT.pack(4, n, visits, 4, 4) for n, visits in events)
                path.write_bytes(trace([(1, 40), (2, 20), (1, 20), (2, 20)]))
                check_costs(path)
                path.write_bytes(trace([(1, 20), (2, 40), (1, 20), (1, 20)]))
                with self.assertRaisesRegex(BudgetMiss, "per-function-walks 3 exceeds 2 .* at #1"):
                    check_costs(path)

    @patch("budgets.platform.system", return_value="Darwin")
    @patch("budgets.platform.machine", return_value="arm64")
    @patch("builtins.print")
    def test_binary_and_unreached_budgets(self, output, machine, system):
        with TemporaryDirectory() as root:
            small = Path(root) / "small"
            small.write_bytes(b"\0" * 100)
            check_binary(small, limit=200)
            big = Path(root) / "big"
            big.write_bytes(b"\0" * 300)
            with self.assertRaises(BudgetMiss):
                check_binary(big, limit=200)

            dead = Path(root) / "dead.trace"
            dead.write_bytes(EVENT.pack(5, 1, 1000, 1000, 0) +
                             EVENT.pack(6, 1, 800, 800, 0))
            baseline = ("dead print 1 1000 1000 0 1000 1000 0 0\n"
                        "dead reach 1 800 800 0 800 800 0 0\n")
            with patch.object(Path, "read_text", return_value=baseline):
                with self.assertRaisesRegex(BudgetMiss, "unreached-text-bytes"):
                    check_costs(dead)

                # An equally expensive saved block cannot pay for a discarded print.
                printed = EVENT.pack(5, 1, 800, 800, 0)
                dead.write_bytes(printed + EVENT.pack(6, 2, 800, 800, 0))
                with self.assertRaisesRegex(BudgetMiss, "unreached-block-bytes=800"):
                    check_costs(dead)
                dead.write_bytes(printed + EVENT.pack(9, 2, 800, 800, 0))
                check_costs(dead)
                dead.write_bytes(printed + EVENT.pack(9, 2, 800, 800, 1))
                with self.assertRaisesRegex(ValueError, "unmatched new block"):
                    check_costs(dead)

    def test_body(self):
        self.assertIsNone(overrun("rows", 10, 8))
        one = overrun("rows", 13, 8, [(5, "a"), (8, "b")])
        self.assertIn("remove=3 largest=b@8 min-events=1 largest-limit=5", one)
        many = overrun("rows", 13, 3, [(5, "a"), (8, "b")])
        self.assertIn("min-events=2", many)
        self.assertNotIn("largest-limit", many)


if __name__ == "__main__":
    unittest.main()
