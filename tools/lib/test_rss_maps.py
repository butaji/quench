"""First-touch attribution for the no-JIT memory diagnostic."""
import csv
import io
from pathlib import Path
import runpy
import sys
import unittest
from contextlib import redirect_stderr
from unittest.mock import patch

TOOLS = Path(__file__).resolve().parents[1]
with patch.object(sys, "path", [str(TOOLS), *sys.path]):
    from lib.startup_trace import StartupTrace
    from lib.window_owners import WindowOwners
    RSS = runpy.run_path(str(TOOLS / "rss-maps.py"))
PAGE = RSS["PAGE"]



class StartupMarkerTests(unittest.TestCase):
    def test_program_prepared_marker_warns_when_absent_and_labels_when_seen(self):
        trace = StartupTrace()
        trace.symbol(0x1000, "main")
        trace.instruction(0x1000, 0)
        warning = io.StringIO()
        output = io.StringIO()
        with redirect_stderr(warning), patch("sys.stdout", output):
            trace.write({}, {"r-xp": set()})
        self.assertIn("quench_program_prepared", warning.getvalue())
        self.assertTrue(output.getvalue().startswith("from_marker,next_marker"))
        trace = StartupTrace()
        trace.symbol(0x1000, "quench_program_prepared")
        trace.instruction(0x1000, 0)
        trace.require_markers()
        self.assertEqual(trace.boundaries[1][0], "program_prepared")

    def test_install_program_is_not_used_as_a_prepared_proxy(self):
        trace = StartupTrace()
        trace.symbol(0x1000, "<quench_runtime::vm::Vm>::install_program")
        trace.instruction(0x1000, 0)
        self.assertEqual(trace.seen, set())
        with self.assertRaisesRegex(SystemExit, "No startup symbols executed"):
            trace.require_markers()

class FirstTouchTests(unittest.TestCase):
    def test_lifetime_charges_idle_pages_and_retires_last_use(self):
        groups = {("r-xp", PAGE, "start+run"): 2, ("r-xp", PAGE, "boot"): 1,
                  ("r-xp", 1, "run"): 7}
        rows = RSS["phase_lifetimes"](["start", "boot", "run", "exit"], groups)
        self.assertEqual(list(rows), [
            ["start", "r-xp", 1, 0, 0, 0, 0],
            ["boot", "r-xp", 1, 0, 0, 0, 0],
            ["run", "r-xp", 1, 7, 7, 7, 7],
            ["exit", "r-xp", 1, 0, 0, 0, 0],
            ["start", "r-xp", PAGE, 2 * PAGE, 2 * PAGE, 2 * PAGE, 0],
            ["boot", "r-xp", PAGE, PAGE, PAGE, 3 * PAGE, PAGE],
            ["run", "r-xp", PAGE, 0, 2 * PAGE, 2 * PAGE, 2 * PAGE],
            ["exit", "r-xp", PAGE, 0, 0, 0, 0],
        ])

    def test_recurring_and_absent_entries(self):
        trace = StartupTrace()
        trace.symbol(PAGE - 1, "main")
        trace.symbol(7, "quench_entry_compiled")
        trace.symbol(8, "foo::generated_row::<X>")
        trace.symbol(9, "foo::generated_row::<Y>")
        lines = [b"I  1,1", f"I  {PAGE - 1:x},2".encode(), f" L {3 * PAGE - 1:x},2".encode(),
                 b"I  8,1", b"I  9,1", f"I  {PAGE - 1:x},2".encode()]
        pages = RSS["first_references"](lines, startup=trace)
        image = {"r-xp": {0, 1}, "r--p": {2}}
        self.assertEqual(list(trace.intervals(pages, image)), [
            ["start", "main", 1, 0, 1],
            ["main", "generated_row", 1, 1, 1],
            ["generated_row", "exit", 3, 0, 0],
        ])

    def test_phase_footprints_separate_reuse_from_neighbors(self):
        trace = StartupTrace()
        trace.symbol(64, "main")
        trace.symbol(128, "quench_entry_compiled")
        image = {"r-xp": {0}, "r--p": {1}}
        lines = [b"I  1,1", f" L {PAGE - 1:x},2".encode(), b"I  40,1",
                 f" L {PAGE:x},2".encode(), b"I  80,1", b"I  40,1",
                 f" L {PAGE * 2:x},1".encode()]
        RSS["first_references"](lines, RSS["image_coverage"](image), trace)
        traces = {key: RSS["mapped_accesses"](image, masks)
                  for key, masks in trace.accesses.items()}
        groups = RSS["footprint_groups"](traces)
        self.assertEqual(groups["r-xp", PAGE, "start+main+entry_compiled"], 1)
        self.assertEqual(groups["r-xp", 1, "main+entry_compiled"], 1)
        self.assertEqual(groups["r--p", 1, "start+main"], 1)
        self.assertEqual(groups["r--p", 1, "main"], 1)
        self.assertEqual(sum(n for (_, unit, _), n in groups.items() if unit == 1), 6)
        self.assertNotIn(2, trace.accesses["entry_compiled"])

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

    def test_footprints_distinguish_bytes_lines_and_pages(self):
        code, data = ("r-xp", 1), ("r--p", 2)
        groups = RSS["footprint_groups"]({
            "lua": {code: 0b11 | (1 << 63), data: 1},
            "js": {code: 0b110 | (1 << 64)},
            "wasm": {code: 0b1010 | (1 << (PAGE - 1))},
        })
        self.assertEqual(groups, {
            ("r-xp", 1, "lua"): 2,
            ("r-xp", 1, "js"): 2,
            ("r-xp", 1, "wasm"): 2,
            ("r-xp", 1, "lua+js+wasm"): 1,
            ("r-xp", 64, "lua+js+wasm"): 1,
            ("r-xp", 64, "js"): 1,
            ("r-xp", 64, "wasm"): 1,
            ("r-xp", PAGE, "lua+js+wasm"): 1,
            ("r--p", 1, "lua"): 1,
            ("r--p", 64, "lua"): 1,
            ("r--p", PAGE, "lua"): 1,
        })

    def test_partition_reconstructs_every_case_without_overlap(self):
        masks = {"a": 0b10101111, "b": 0b11010111, "c": 0b11111011, "d": 0b00001100}
        groups = RSS["partition_masks"](masks)
        union = 0
        for bits in groups.values():
            self.assertFalse(union & bits)
            union |= bits
        for label, mask in masks.items():
            self.assertEqual(sum(bits for cases, bits in groups.items()
                                 if label in cases.split("+")), mask)

    def test_symbol_footprint_counts_distinct_bytes_by_symbol(self):
        # Two traces share bytes within a symbol, retain disjoint bytes there,
        # and touch bytes on either side of both a symbol and page boundary.
        traces = {
            "a": {("r-xp", 0): 0b11110, ("r-xp", 1): 0b111},
            "b": {("r-xp", 0): 0b11100, ("r-xp", 1): 0b110},
        }
        names = {0: "alpha", 1: "alpha", 2: "alpha", 3: "alpha",
                 4: "beta", PAGE: "?", PAGE + 1: "gamma", PAGE + 2: "gamma"}
        lookup = lambda address: names.get(address, "?")
        result = RSS["symbol_footprint"](traces, lookup)
        self.assertEqual(result["r-xp", "a+b", "alpha"], 2)
        self.assertEqual(result["r-xp", "a", "alpha"], 1)
        self.assertEqual(result["r-xp", "a+b", "beta"], 1)
        self.assertEqual(result["r-xp", "a", "?"], 1)
        self.assertEqual(result["r-xp", "a+b", "gamma"], 2)
        groups = RSS["footprint_groups"](traces)
        self.assertEqual(sum(result.values()), sum(n for (mode, unit, _), n in groups.items()
                                                    if mode == "r-xp" and unit == 1))



@unittest.skipUnless(PAGE == 4096, "window fixtures assume 4 KiB pages")
class WindowGroupTests(unittest.TestCase):
    def test_window_groups_deduplicates_pages_across_phases(self):
        image = {"r-xp": set(range(16))}
        traces = {
            "start": {("r-xp", 1): 1, ("r-xp", 2): 1},
            "boot": {("r-xp", 2): 1, ("r-xp", 4): 1},
        }
        self.assertEqual(RSS["window_groups"](image, traces), {
            ("r-xp", PAGE, "start+boot"): 16,
        })

    def test_window_groups_respects_alignment_and_image_gaps(self):
        window_pages = 65536 // PAGE
        image = {"r-xp": set(range(window_pages - 2, window_pages + 2))}
        traces = {"start": {("r-xp", window_pages - 1): 1,
                             ("r-xp", window_pages): 1}}
        self.assertEqual(RSS["window_groups"](image, traces), {
            ("r-xp", PAGE, "start"): 4,
        })
        image = {"r-xp": {1, 2, 4, 5}}
        traces = {"start": {("r-xp", 1): 1, ("r-xp", 4): 0}}
        self.assertEqual(RSS["window_groups"](image, traces), {
            ("r-xp", PAGE, "start"): 2,
        })

    def test_window_groups_never_mix_permissions(self):
        image = {"r-xp": {0, 1}, "r--p": {2, 3}}
        traces = {"start": {("r-xp", 0): 1}}
        self.assertEqual(RSS["window_groups"](image, traces), {
            ("r-xp", PAGE, "start"): 2,
        })

    def test_window_groups_unions_phase_lifetime_per_image_page(self):
        image = {"r-xp": set(range(8))}
        traces = {
            "start": {("r-xp", 0): 1, ("r-xp", 1): 1},
            "boot": {("r-xp", 2): 1},
            "run": {("r-xp", 1): 1, ("r-xp", 3): 1},
        }
        self.assertEqual(RSS["window_groups"](image, traces), {
            ("r-xp", PAGE, "start+boot+run"): 8,
        })

    def test_window_groups_models_v618_vma_clamp_and_overlap_union(self):
        image = {"r-xp": set(range(3, 33))}
        traces = {
            "start": {("r-xp", 5): 1},
            "run": {("r-xp", 16): 1},
        }
        self.assertEqual(RSS["window_groups"](image, traces), {
            ("r-xp", PAGE, "start"): 13,
            ("r-xp", PAGE, "start+run"): 3,
            ("r-xp", PAGE, "run"): 13,
        })

    def test_window_groups_clip_at_512_page_pte_boundary(self):
        image = {"r-xp": set(range(500, 520))}
        traces = {"start": {("r-xp", 510): 1}}
        self.assertEqual(RSS["window_groups"](image, traces), {
            ("r-xp", PAGE, "start"): 12,
        })


class StartupSymbolTests(unittest.TestCase):
    def test_phase_symbol_rows_conserve_distinct_bytes_and_exact_sets(self):
        traces = {
            "start": {("r-xp", 0): 0b1111},
            "compile": {("r-xp", 0): 0b1100},
            "run": {("r-xp", 0): 0b10000},
        }
        names = {0: "alpha", 1: "alpha", 2: "beta", 3: "beta", 4: "alpha"}
        lookup = lambda address: names.get(address, "?")
        output = io.StringIO()
        with patch.dict(RSS["write_symbols"].__globals__, image_symbols=lambda _: lookup):
            RSS["write_symbols"](csv.writer(output), "abc", traces, "phases", "fake-bin")
        rows = list(csv.DictReader(io.StringIO(output.getvalue())))
        actual = {(r["mapping"], r["phases"], r["symbol"]): int(r["footprint_bytes"]) for r in rows}
        self.assertEqual(actual, {
            ("r-xp", "start", "alpha"): 2,
            ("r-xp", "start+compile", "beta"): 2,
            ("r-xp", "run", "alpha"): 1,
        })
        union = 0
        for case in traces.values():
            union |= case["r-xp", 0]
        self.assertEqual(sum(actual.values()), union.bit_count())

    def test_startup_symbols_cli_wiring(self):
        calls = []
        def startup(launcher, peak, binary, argv, report):
            calls.append((str(binary), argv[1:], report))
        globals_ = RSS["main"].__globals__
        with patch.dict(globals_, startup_trace=startup), \
             patch.object(RSS["shutil"], "which", side_effect=lambda path: path), \
             patch.object(RSS["subprocess"], "run"):
            for flag in ("--startup-symbols", "--window-owners"):
                with self.subTest(flag=flag):
                    RSS["main"]([flag, "fake-quench", "--no-jit", "fixture.js"])
        expected = (str(Path.cwd() / "fake-quench"), ["--no-jit", "fixture.js"])
        self.assertEqual(calls, [(*expected, "--startup-symbols"), (*expected, "--window-owners")])


@unittest.skipUnless(PAGE == 4096, "window fixtures assume 4 KiB pages")
class WindowOwnerTests(unittest.TestCase):
    def test_first_references_attribute_data_to_issuing_pc_and_write_windows(self):
        names = {0x1000: "alpha", 0x1100: "beta", 0x3000: "beta",
                 0x4000: "odd+symbol", 0x6000: ""}
        owners = WindowOwners(lambda pc: names.get(pc))
        refs = [b"I  1000,1", b" L 2500,1", b"I  1100,1", b" M 2600,1",
                b"I  3000,1", b"I  4000,1", b" S 5500,1", b"I  6000,1", b" L 7500,1"]
        image = {"r-xp": {1, 3, 4, 6}, "r--p": {2, 5, 7}}
        RSS["first_references"](refs, coverage=RSS["image_coverage"](image), startup=owners)
        output = io.StringIO()
        owners.write(csv.writer(output), "sha", image, RSS["window_neighbors"])
        rows = list(csv.DictReader(io.StringIO(output.getvalue())))
        self.assertEqual(list(rows[0].keys()), [
            "sha256", "mapping", "instruction_symbol", "touched_pages",
            "exclusive_pages", "window_pages", "exclusive_window_pages"])
        actual = {(r["mapping"], r["instruction_symbol"]): tuple(int(r[k]) for k in
                  ("touched_pages", "exclusive_pages", "window_pages", "exclusive_window_pages"))
                  for r in rows}
        self.assertEqual(actual, {
            ("r-xp", "alpha"): (1, 0, 1, 0),
            ("r-xp", "beta"): (2, 1, 3, 0),
            ("r-xp", "odd+symbol"): (1, 1, 2, 0),
            ("r-xp", "?"): (1, 1, 1, 1),
            ("r--p", "alpha"): (1, 0, 1, 0),
            ("r--p", "beta"): (1, 0, 1, 0),
            ("r--p", "odd+symbol"): (1, 1, 1, 1),
            ("r--p", "?"): (1, 1, 1, 1),
        })

    def test_empty_trace_fails_before_writing_header(self):
        owners = WindowOwners(lambda _: "symbol")
        output = io.StringIO()
        with self.assertRaises(ValueError):
            owners.write(csv.writer(output), "sha", {"r-xp": {1}}, RSS["window_neighbors"])
        self.assertEqual(output.getvalue(), "")
