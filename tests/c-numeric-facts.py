"""Compile QC numeric facts as C and check the executable, including the float-to-int helper."""
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
QX = ROOT / "target/release/qx"


def printed(directory, body):
    source = directory / "facts.qc"
    source.write_text(body + "\n")
    return subprocess.check_output([QX, "show", "c", source], cwd=ROOT, timeout=15, text=True)


def check(directory, body, expected, conversion=False):
    text = printed(directory, body)
    assert "// not C" not in text, text
    assert ("static inline int64_t to_int(" in text) == conversion, text
    program = directory / "facts"
    subprocess.run(["cc", "-O3", "-Wall", "-Werror", "-x", "c", "-", "-o", program, "-lm"],
                   input=text, text=True, check=True, timeout=15)
    assert subprocess.check_output([program], timeout=5, text=True) == expected + "\n"


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    check(root, "(define (next-index i) (-> (int) int) (%said-below (%add i 1) 5001)) (next-index 4999)", "5000")
    check(root, "(define (half x) (-> (float) float) (%said-float (%fdiv x 2.0))) (half 3.0)", "1.5")
    check(root, "(define (whole x) (-> (float) int) (%said-int (%f2i x))) (whole 42.875)", "42", True)
    dynamic = printed(root, "(define (bounded i n) (-> (int int) int) (%said-below i n)) (bounded 41 50)")
    assert "does %said-below" in dynamic, dynamic
