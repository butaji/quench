from pathlib import Path
import sys
import tempfile
import unittest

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
