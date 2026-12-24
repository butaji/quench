"""Run with python3 tests/js-rejections.py QUENCH [IMAGE]."""
from pathlib import Path
import subprocess
import sys
import tempfile

cases = [
    ('Promise.reject(undefined)', 'Uncaught (in promise) undefined'),
    ('Promise.reject(null)', 'Uncaught (in promise) null'),
    ('Promise.reject(false)', 'Uncaught (in promise) false'),
    ('Promise.reject("one"); Promise.reject("two")', 'Uncaught (in promise) one'),
    ('let p = Promise.reject("one"); Promise.reject("two"); p.catch(() => {})',
     'Uncaught (in promise) two'),
    ('let p = Promise.reject("one"); Promise.resolve().then(() => p.catch(() => {}))', ''),
    ('let a = Promise.reject("one"); Promise.reject("two"); '
     'let c = Promise.reject("three"); Promise.reject("four"); '
     'Promise.resolve().then(() => { a.catch(() => {}); c.catch(() => {}); })',
     'Uncaught (in promise) two'),
    ('let a = Promise.reject("one"); let b = Promise.reject("two"); '
     'b.catch(() => {}); a.catch(() => {})', ''),
    ('Promise.reject("one"); throw "body"', 'Uncaught body'),
    ('Promise.reject({toString() { throw "oops"; }})', 'Uncaught (in promise) unprintable'),
    ('Promise.reject("one"); Promise.reject({toString() { print("unexpected"); }})',
     'Uncaught (in promise) one'),
]

with tempfile.TemporaryDirectory() as directory:
    script = Path(directory) / "rejection.js"
    for source, message in cases:
        script.write_text(source)
        expected = (1, "", f"quench: {message}\n") if message else (0, "", "")
        for flags in (["--no-jit"], []):
            run = subprocess.run([*sys.argv[1:], *flags, script], capture_output=True,
                                 text=True, timeout=10)
            actual = run.returncode, run.stdout, run.stderr
            if actual != expected:
                raise SystemExit(f"{source} {flags} expected {expected!r}, got {actual!r}")
