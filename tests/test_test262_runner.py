"""Focused checks for native Test262 runner mode boundaries."""
import importlib.util
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch


RUNNER_PATH = Path(__file__).with_name("test262.py")
SPEC = importlib.util.spec_from_file_location("test262_runner", RUNNER_PATH)
runner = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(runner)


class NativeModuleRunnerTests(unittest.TestCase):
    def test_parse_negative_has_no_harness_even_with_include(self):
        with tempfile.TemporaryDirectory() as directory:
            harness = Path(directory)
            (harness / "assert.js").write_bytes(b"assert = 1;")
            (harness / "sta.js").write_bytes(b"sta = 1;")
            (harness / "included.js").write_bytes(b"included = 1;")
            meta = {"includes": ["included.js"], "negative": {"phase": "parse", "type": "SyntaxError"}}
            self.assertEqual(runner.prelude(harness, meta), b"")

    def test_module_parse_negative_with_dependency_is_unsupported(self):
        with tempfile.TemporaryDirectory() as directory:
            suite = Path(directory)
            test_root = suite / "test"
            test_root.mkdir()
            case = test_root / "parse.js"
            case.write_text("/*---\nnegative: {phase: parse, type: SyntaxError}\nflags: [module]\nincludes: [assert.js]\n---*/\nimport './bad-dependency.js';\n")
            with patch.object(runner.subprocess, "run") as run:
                result = runner.check(case, suite, ["quench"], 2, modules=True, native=True)
            self.assertEqual(result, [("module", "unsupported", "module parse-only mode unavailable")])
            run.assert_not_called()

    def test_dependency_syntax_error_diagnostic_does_not_pass_as_root_parse(self):
        run = subprocess.CompletedProcess(
            ["quench"], 1, b"", b"js: SyntaxError: eval:3: '}' expected near <eof>\n"
        )
        self.assertEqual(
            runner.verdict(run, {"phase": "parse", "type": "SyntaxError"}, False,
                           filename="parse.js", module=True, native=True)[0],
            "fail",
        )

    def test_main_runtime_syntax_error_does_not_pass_as_parse_error(self):
        run = subprocess.CompletedProcess(
            ["quench"], 1, b"", b"js: SyntaxError: eval:1: unexpected symbol near 'v'\n"
        )
        self.assertEqual(
            runner.verdict(run, {"phase": "parse", "type": "SyntaxError"}, False,
                           filename="parse.js", module=True, native=True)[0],
            "fail",
        )

    def test_native_module_resolution_negative_stays_unsupported(self):
        reason = runner.unsupported(["module"], {"phase": "resolution", "type": "SyntaxError"},
                                    modules=True, typed=False, agents=False)
        self.assertEqual(reason, "negative resolution SyntaxError")

    def test_existing_script_diagnostic_keeps_inline_harness(self):
        with tempfile.TemporaryDirectory() as directory:
            suite = Path(directory)
            test_root = suite / "test"
            test_root.mkdir()
            harness_root = suite / "harness"
            harness_root.mkdir()
            (harness_root / "assert.js").write_bytes(b"globalThis.fromHarness = 1;\n")
            (harness_root / "sta.js").write_bytes(b"\n")
            case = test_root / "case.js"
            case.write_text("/*---\ndescription: runner test\n---*/\nprint(fromHarness);\n")
            captured = {}

            def fake_run(invocation, **kwargs):
                captured["source"] = (Path(kwargs["cwd"]) / "case.js").read_bytes()
                return subprocess.CompletedProcess(invocation, 0, b"", b"")

            with patch.object(runner.subprocess, "run", fake_run):
                result = runner.check(case, suite, ["quench"], 2, native=True)
            self.assertEqual(result, [("sloppy", "pass", ""), ("strict", "pass", "")])
            self.assertIn(b"fromHarness = 1", captured["source"])


if __name__ == "__main__":
    unittest.main()
