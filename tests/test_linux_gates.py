from pathlib import Path
import sys
import tempfile
import unittest
from decimal import Decimal

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bench"))
import linux_gates as gates


class LinuxGateCompleteness(unittest.TestCase):
    def log(self, text):
        tmp = tempfile.TemporaryDirectory()
        path = Path(tmp.name) / "board-sample.log"
        path.write_text(text)
        self.addCleanup(tmp.cleanup)
        return path

    def test_distinguishes_no_jit_commands_and_native_cpp_paths(self):
        self.assertEqual(gates.engine("/usr/bin/node --jitless"), "node-no-jit")
        self.assertEqual(gates.engine("/usr/bin/luajit -joff"), "luajit-no-jit")
        self.assertEqual(gates.engine("/tmp/awfy-dynamic-current"), "native-c-dynamic")
        self.assertEqual(gates.engine("/tmp/awfy-static-current"), "native-c-static")

    def test_empty_mode_emits_missing_rows(self):
        rows = gates.rows_from_log(self.log(""), "js", "sample", "no-jit", "base", js=True)
        self.assertEqual(len(rows), len(gates.METRICS))
        self.assertTrue(all(row[9] == "missing" for row in rows))
        self.assertIn("node-no-jit", rows[0][10])

    def test_partial_mode_is_retained_but_not_credited(self):
        path = self.log(
            "sample-js-no-jit ref1 /usr/bin/node --jitless "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        rows = gates.rows_from_log(path, "js", "sample", "no-jit", "base", js=True)
        self.assertTrue(all(row[9] == "measured" for row in rows))
        self.assertTrue(all("missing_ref=" in row[10] for row in rows))
        self.assertIn("quickjs", rows[0][10])
        self.assertIn("bun-no-jit", rows[0][10])

    def test_lua_default_uses_only_the_matched_luajit_reference(self):
        path = self.log(
            "sample-default ref1 /tmp/lua-5.5.1 start-ns=1 limit=0.1 "
            "run-ns=1 limit=0.1 rss-bytes=1 limit=0.1\n"
            "sample-default ref2 /tmp/luajit start-ns=1 limit=2 "
            "run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        rows = gates.rows_from_log(path, "lua", "sample", "default", "base")
        self.assertTrue(all("ref-lines=2" in row[10] for row in rows))
        self.assertTrue(all("limiter=luajit" in row[10] for row in rows))
        self.assertTrue(all("missing_ref=" not in row[10] for row in rows))

    def test_js_mode_prefers_primary_only_for_strict_reference_superset(self):
        primary = self.log(
            "sample-js-default ref1 /usr/bin/node "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
            "sample-js-default ref2 /usr/bin/bun "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        valid = self.log(
            "sample-js-default ref1 /usr/bin/node "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        self.assertEqual(gates.preferred_js_mode_path(primary, valid, "sample", "default"), primary)

        tied_primary = self.log(
            "sample-js-default ref1 /usr/bin/node "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        tied_valid = self.log(
            "sample-js-default ref1 /usr/bin/node "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        self.assertEqual(gates.preferred_js_mode_path(tied_primary, tied_valid, "sample", "default"), tied_valid)

    def test_one_verified_native_variant_satisfies_aot(self):
        path = self.log(
            "sample-js-aot ref1 /tmp/awfy-static-current "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
            "sample-js-aot ref2 /tmp/sample.bun-aot "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        rows = gates.rows_from_log(path, "js", "sample", "aot", "base", js=True)
        self.assertTrue(all("missing_ref=" not in row[10] for row in rows))

    def test_standard_aot_keeps_failed_bun_reference_partial(self):
        path = self.log(
            " [1ms] compile /tmp/sample.bun-aot\n"
            "sample aot ok first 1ms\n"
            "sample aot ['/tmp/sample.bun-aot', '0'] status 256, verification failed\n"
            "sample-js-aot ref1 /tmp/sample-static "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        refs = gates.js_aot_refs(path, "sample")
        gates.validate_js_aot_override(path, "sample", refs, strict_refs=False)
        rows = gates.rows_from_log(path, "js", "sample", "aot", "base", js=True,
                                   missing_refs=gates.failed_engines(path, "sample", "aot"))
        self.assertTrue(all("bun-aot" in row[10] for row in rows))

    def test_raw_candidate_uses_only_consistent_measure_rows(self):
        path = self.log(
            "sample-js-default ref1 /usr/bin/node "
            "start-ns=10 limit=20 run-ns=20 limit=40 rss-bytes=30 limit=60\n"
            "sample-js-default ref2 /usr/bin/bun "
            "start-ns=10 limit=20 run-ns=20 limit=40 rss-bytes=30 limit=60\n"
            "sample-js-default init-rss-bytes=999999\n"
        )
        self.assertEqual(gates.raw_candidate(path, "sample", "default", js=True),
                         ("10", "20", "30"))

    def test_conflicting_candidate_measure_rows_are_rejected(self):
        path = self.log(
            "sample-default ref1 /tmp/luajit "
            "start-ns=10 limit=20 run-ns=20 limit=40 rss-bytes=30 limit=60\n"
            "sample-default ref2 /tmp/luajit "
            "start-ns=11 limit=20 run-ns=20 limit=40 rss-bytes=30 limit=60\n"
        )
        with self.assertRaisesRegex(ValueError, "conflicting"):
            gates.raw_candidate(path, "sample", "default")

    def test_zero_raw_cost_is_invalid_not_a_winning_measurement(self):
        measurements = {"aot": ("0", "100", "1000"),
                        "default": ("20", "200", "2000"),
                        "no-jit": ("30", "300", "3000")}
        work = {mode: {metric: "same-input" for metric in gates.METRICS}
                for mode in gates.MODES}
        rows = gates.strict_mode_order("js", "sample", measurements, work)
        self.assertEqual(rows[0][8:10], ("invalid", "pass"))
        self.assertEqual(rows[0][-1], "invalid")

    def test_logged_input_hashes_are_exact_and_malformed_metadata_fails(self):
        digest = "a" * 64
        path = self.log(f"input-sha256 sample full={digest} startup={'b' * 64} aot={'c' * 64}\n")
        self.assertEqual(gates.logged_input_hashes(path, "js", "sample"),
                         {"full": digest, "startup": "b" * 64, "aot": "c" * 64})
        malformed = self.log("input-sha256 sample not-a-sha\n")
        with self.assertRaisesRegex(ValueError, "malformed input hash"):
            gates.logged_input_hashes(malformed, "js", "sample")

    def test_strict_mode_order_passes_only_both_strict_pairs(self):
        measurements = {
            "aot": ("10", "100", "1000"),
            "default": ("20", "200", "2000"),
            "no-jit": ("30", "300", "3000"),
        }
        work = {mode: {metric: "same-input" for metric in gates.METRICS}
                for mode in gates.MODES}
        rows = gates.strict_mode_order("lua", "sample", measurements, work)
        self.assertEqual(len(rows), 3)
        self.assertTrue(all(row[8:10] == ("pass", "pass") and row[-1] == "pass"
                            for row in rows))
        self.assertEqual(rows[0][6:8], (Decimal("100"), Decimal("50")))

    def test_ties_fail_only_the_tied_transition(self):
        measurements = {
            "aot": ("10", "100", "1000"),
            "default": ("10", "200", "2000"),
            "no-jit": ("30", "300", "3000"),
        }
        work = {mode: {metric: "same-input" for metric in gates.METRICS}
                for mode in gates.MODES}
        rows = gates.strict_mode_order("js", "sample", measurements, work)
        self.assertEqual(rows[0][8:10], ("fail", "pass"))
        self.assertEqual(rows[0][-1], "fail")
        self.assertTrue(all(row[8:10] == ("pass", "pass") and row[-1] == "pass"
                            for row in rows[1:]))

    def test_missing_third_mode_keeps_available_pair_evaluable(self):
        measurements = {"aot": ("10", "100", "1000"),
                        "default": ("20", "200", "2000")}
        work = {mode: {metric: "same-input" for metric in gates.METRICS}
                for mode in measurements}
        rows = gates.strict_mode_order("js", "sample", measurements, work)
        self.assertTrue(all(row[8:10] == ("pass", "missing") and row[-1] == "missing"
                            for row in rows))

    def test_unequal_work_invalidates_only_the_affected_transition(self):
        measurements = {"aot": ("10", "100", "1000"),
                        "default": ("20", "200", "2000"),
                        "no-jit": ("30", "300", "3000")}
        work = {mode: {metric: "same-input" for metric in gates.METRICS}
                for mode in gates.MODES}
        work["aot"]["startup"] = "different-startup-input"
        rows = gates.strict_mode_order("lua", "sample", measurements, work)
        self.assertEqual(rows[0][8:10], ("unequal-work", "pass"))
        self.assertEqual(rows[0][-1], "unequal-work")
        self.assertEqual(rows[1][-1], "pass")

    def test_external_reference_failure_does_not_change_raw_order(self):
        path = self.log(
            "sample-default ref1 /tmp/luajit "
            "start-ns=50 limit=20 run-ns=50 limit=20 rss-bytes=50 limit=20\n"
        )
        external = gates.rows_from_log(path, "lua", "sample", "default", "base")
        self.assertTrue(all(float(row[4]) > float(row[6]) for row in external))
        measurements = {"aot": ("10", "100", "1000"),
                        "default": ("20", "200", "2000"),
                        "no-jit": ("30", "300", "3000")}
        work = {mode: {metric: "same-input" for metric in gates.METRICS}
                for mode in gates.MODES}
        order = gates.strict_mode_order("lua", "sample", measurements, work)
        self.assertTrue(all(row[-1] == "pass" for row in order))

    def test_override_requires_successful_bun_compile_record(self):
        path = self.log(
            "sample aot ok first 1ms\n"
            "sample-js-aot ref1 /tmp/sample-static "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
            "sample-js-aot ref2 /tmp/sample.bun-aot "
            "start-ns=1 limit=2 run-ns=1 limit=2 rss-bytes=1 limit=2\n"
        )
        with self.assertRaisesRegex(ValueError, "missing successful Bun AOT compile"):
            gates.validate_js_aot_override(path, "sample", gates.js_aot_refs(path, "sample"))


if __name__ == "__main__":
    unittest.main()
