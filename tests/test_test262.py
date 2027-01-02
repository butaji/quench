"""Test262 adapter without a checkout of the JavaScript suite."""
from pathlib import Path
import subprocess
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import test262


def process(code=0, stderr=b"", stdout=b""):
    return subprocess.CompletedProcess([], code, stdout, stderr)


class Runner(unittest.TestCase):
    def setUp(self):
        work = TemporaryDirectory()
        self.addCleanup(work.cleanup)
        self.suite = Path(work.name)
        self.test = self.suite / "test.js"
        harness = self.suite / "harness"
        harness.mkdir()
        for name in ("assert.js", "sta.js", "doneprintHandle.js", "extra.js"):
            (harness / name).write_text(name)
        self.seen = []
        self.harness = []

    def check(self, source, outcome=None, **options):
        self.test.write_bytes(source)

        def execute(args, cwd, timeout, **kwargs):
            if options.get("native") and b"phase: parse" in source:
                self.assertEqual(args, ["quench", "aot", "case.js", "probe"])
            elif options.get("native"):
                self.assertEqual(args, ["quench", "case.js"])
            elif "--preload" in args:
                self.assertEqual(args, ["quench", "--js", "--preload", "harness.js", "case.js"])
                self.harness.append((Path(cwd) / args[-2]).read_bytes())
            else:
                self.assertEqual(args, ["quench", "--js", "case.js"])
            self.seen.append((Path(cwd) / "case.js").read_bytes())
            if isinstance(outcome, Exception):
                raise outcome
            return outcome or process()

        with patch("test262.subprocess.run", execute):
            return test262.check(self.test, self.suite, ["quench"], 1, **options)

    def test_modes_and_includes(self):
        source = b"/*---\nflags: [async]\nincludes:\n  - extra.js\n---*/\r\n"
        results = self.check(source, process(stdout=b"Test262:AsyncTestComplete\n"))
        body = b"assert.js\nsta.js\ndoneprintHandle.js\nextra.js\n"
        self.assertEqual(self.harness, [body, body])
        self.assertEqual(self.seen, [source, b'"use strict";\n' + source])
        self.assertEqual(results, [("sloppy", "pass", ""), ("strict", "pass", "")])

    def test_native_scripts(self):
        source = b"/*---\nincludes: [extra.js]\n---*/\r\n"
        self.check(source, native=True)
        script = b"assert.js\nsta.js\nextra.js\n" + source
        self.assertEqual(self.seen, [script, b'"use strict";\n' + script])
        raw = b"/*---\nflags: [raw]\n---*/\r\n"
        self.assertEqual(self.check(raw, process(5, b"error"), native=True)[0][1], "fail")
        self.assertEqual(self.seen[-1], raw)
        bad = b"/*---\nflags: [onlyStrict]\nnegative: {phase: parse, type: SyntaxError}\n---*/?"
        error = process(1, b"js: case.js:2: unexpected symbol near '?'")
        self.assertEqual(self.check(bad, error, native=True)[0][1], "pass")
        self.assertEqual(self.seen[-1], b'"use strict";\n' + bad)
        self.assertEqual(self.check(bad, process(-11), native=True)[0][1], "fail")
        self.assertEqual(self.check(b"/*---\nflags: [module]\n---*/", native=True, modules=True)[0][1], "unsupported")

        for meta in (b"features: [dynamic-import]", b"flags: [CanBlockIsFalse]"):
            results = self.check(b"/*---\n" + meta + b"\n---*/", native=True)
            self.assertEqual([r[1] for r in results], ["unsupported"] * 2)

    def test_native_async(self):
        source = b"/*---\nflags: [async, noStrict]\n---*/"
        message = b"Test262:AsyncTestComplete\n"
        tagged = b"6162" + message
        with patch("test262.os.urandom", return_value=b"ab"):
            for rc, out in ((0, b""), (0, message), (0, tagged * 2), (1, tagged),
                            (0, b"6162Test262:AsyncTestFailure: bad\n" + tagged)):
                self.assertEqual(self.check(source, process(rc, stdout=out), native=True)[0][1], "fail")
            self.assertEqual(self.check(source, process(stdout=tagged), native=True)[0][1], "pass")
        self.assertIn(b'doneprintHandle.js\nreturn $DONE;', self.seen[-1])
        self.assertIn(b'log("6162" + s)', self.seen[-1])

    def test_raw_and_fixtures(self):
        source = b"\xef\xbb\xbf/*---\nflags: [raw]\n---*/\r1\r\n"
        self.check(source)
        self.assertEqual(self.seen, [source])
        self.assertFalse(self.harness)
        (self.suite / "dep_FIXTURE.js").touch()
        with self.assertRaises(ValueError):
            test262.files(self.suite, ["dep_FIXTURE.js"])

    def test_parse_negative(self):
        source = b"/*---\nflags: [onlyStrict]\nnegative:\n  phase: parse\n  type: SyntaxError\n---*/\n?"
        error = b"js: case.js:7: unexpected symbol near '?'\n"
        self.assertEqual(self.check(source, process(1, error)), [("strict", "pass", "")])
        self.assertEqual(self.seen, [b'"use strict";\n' + source])
        self.assertFalse(self.harness)
        typed = b"js: case.js: SyntaxError: Unexpected token"
        self.assertEqual(self.check(source, process(2, typed)), [("strict", "pass", "")])
        for outcome in (process(1, typed), process(2, typed.replace(b"case.js", b"harness.js")),
                        process(2, typed.replace(b"SyntaxError", b"TypeError")),
                        process(2, b"js: case.js: SyntaxError: "), process(2, b"Uncaught " + typed),
                        process(), process(1, error.replace(b"case.js", b"harness.js")), process(1, b"js: SyntaxError"), process(-11, error),
                        process(1, b"js: case.js:7: chunk has too many syntax levels near ?"),
                        process(1, b"js: case.js:7: too many variables near '?'")):
            self.assertEqual(self.check(source, outcome)[0][1], "fail")

    def test_typed_negative(self):
        expectation = {"phase": "runtime", "type": "TypeError"}
        trailer = b"\njs: case.js: runtime TypeError\n"
        result = lambda run: test262.verdict(run, expectation, False)[0]
        self.assertEqual(result(process(4, trailer)), "pass")
        for code in (0, 1, 2, 3, 96, -11):
            self.assertEqual(result(process(code, trailer)), "fail")
        for wrong in (trailer + b"more", trailer.replace(b"case", b"harness"),
                      trailer.replace(b"TypeError", b"Error"), trailer.replace(b"runtime", b"resolution"),
                      b"js: case.js: SyntaxError: unexpected token", b"Uncaught TypeError"):
            self.assertEqual(result(process(4, wrong)), "fail")

    def test_host_notifications(self):
        done = b"Test262:AsyncTestComplete\n"
        note = process(5, b"arbitrary guest error", done)
        self.assertEqual(test262.verdict(note, None, False), ("pass", "arbitrary guest error"))
        self.assertEqual(test262.verdict(note, None, True)[0], "fail")
        self.assertEqual(test262.verdict(note, None, False, module=True)[0], "fail")
        for phase in ("parse", "resolution", "runtime"):
            error = {"phase": phase, "type": "TypeError"}
            self.assertEqual(test262.verdict(note, error, False)[0], "fail")
        for result in (process(5), process(1, note.stderr), process(96, note.stderr),
                       process(0, stdout=b"Test262:AsyncTestFailure:boom\n")):
            self.assertEqual(test262.verdict(result, None, bool(result.stdout))[0], "fail")

    def test_module_origin(self):
        root = self.suite / "test"
        file = root / "nested" / "entry.js"
        file.parent.mkdir(parents=True)
        source = (b"/*---\nflags: [module]\nnegative: {phase: resolution, type: SyntaxError}\n---*/"
                  b'\nimport {x} from "./dep_FIXTURE.js";')
        file.write_bytes(source)
        def execute(args, cwd, **kwargs):
            self.assertEqual(cwd, root)
            self.assertEqual(args[-2:], ["--module", "nested/entry.js"])
            self.assertEqual(args[1:3], ["--js", "--preload"])
            self.assertEqual(Path(args[3]).read_bytes(), b"assert.js\nsta.js\n")
            self.assertEqual((cwd / args[-1]).read_bytes(), source)
            return process(3, b"\njs: nested/entry.js: resolution SyntaxError\n")
        with patch("test262.subprocess.run", execute):
            self.assertEqual(test262.check(file, self.suite, ["engine"], 1, modules=True, typed=True),
                             [("module", "pass", "")])

    def test_dynamic_import_origin(self):
        root = self.suite / "test"
        file = root / "subdir" / "original.js"
        file.parent.mkdir(parents=True)
        source = b"/*---\nfeatures: [dynamic-import]\n---*/\nimport('./dep_FIXTURE.js');"
        file.write_bytes(source)
        for suffix in (".js", ".json", "", ".bin"):
            (file.parent / ("dep_FIXTURE" + suffix)).write_bytes(b"\r\n\xff")
        (file.parent / "escape_FIXTURE.js").symlink_to(self.suite / "harness" / "assert.js")

        def execute(args, cwd, **kwargs):
            self.assertNotEqual(cwd, root)
            self.assertEqual(args[-1], "subdir/original.js")
            self.assertNotIn("--module", args)
            local = cwd / args[-1]
            self.seen.append(local.read_bytes())
            self.assertFalse((local.parent / "escape_FIXTURE.js").exists())
            for suffix in (".js", ".json", "", ".bin"):
                self.assertEqual((local.parent / ("dep_FIXTURE" + suffix)).read_bytes(), b"\r\n\xff")
            return process()
        with patch("test262.subprocess.run", execute):
            test262.check(file, self.suite, ["engine"], 1, modules=True)
        self.assertEqual(self.seen, [source, b'"use strict";\n' + source])
        self.assertEqual(file.read_bytes(), source)
        with self.assertRaises(ValueError):
            test262.script_tree(root, root / "../outside.js", self.suite)

    def test_unsupported(self):
        for tag in (b"flags: [module]\nnegative: {phase: resolution, type: SyntaxError}",
                    b"negative: {phase: runtime, type: SyntaxError}", b"flags: [CanBlockIsFalse]"):
            results = self.check(b"/*---\n" + tag + b"\n---*/")
            self.assertEqual([r[1] for r in results], ["unsupported"] * (1 if b"module" in tag else 2))
        self.assertEqual(self.seen, [])

    def test_async_and_timeout(self):
        source = b"/*---\nflags: [noStrict, async]\n---*/"
        for output in (b"", b"Test262:AsyncTestFailure: bad\nTest262:AsyncTestComplete\n"):
            self.assertEqual(self.check(source, process(stdout=output))[0][:2], ("sloppy", "fail"))
        self.assertEqual(self.check(source, subprocess.TimeoutExpired([], 1)), [("sloppy", "timeout", "1s")])

    def test_agent_configuration(self):
        for flag, value in ((b"CanBlockIsTrue", b"true"), (b"CanBlockIsFalse", b"false")):
            source = b"/*---\nflags: [onlyStrict, " + flag + b"]\n---*/\n"
            self.assertEqual(self.check(source, agents=True), [("strict", "pass", "")])
            self.assertEqual(self.harness[-1], b"$262.agent.setCanBlock(" + value + b");\nassert.js\nsta.js\n")
            self.assertEqual(self.seen[-1], b'"use strict";\n' + source)
            self.assertEqual(self.check(source, process(1), agents=True)[0][1], "fail")
        self.check(b"/*---\nflags: [noStrict]\n---*/", agents=True)
        self.assertEqual(self.harness[-1], b"assert.js\nsta.js\n")
        for flags, status in ((b"CanBlockIsTrue, CanBlockIsFalse", "error"), (b"raw, CanBlockIsFalse", "unsupported")):
            self.assertEqual(self.check(b"/*---\nflags: [" + flags + b"]\n---*/", agents=True)[0][1], status)

    def test_bad_inputs(self):
        for source in (b"", b"/*---\nnegative: null\n---*/", b"/*---\nflags: [\n---*/", b"/*---\nincludes: [missing.js]\n---*/"):
            self.assertEqual(self.check(source)[0][1], "error")
        self.assertEqual(self.seen, [])


if __name__ == "__main__":
    unittest.main()
