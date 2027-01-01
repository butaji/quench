#!/usr/bin/env python3
"""Keep invalid rule samples from satisfying the proof checker."""

from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


ROOT = Path(__file__).resolve().parents[1]


class ProofCheckerTests(unittest.TestCase):
    def check_rejected_rule(self, bad_rule: str) -> None:
        with tempfile.TemporaryDirectory(prefix="quench-check-proofs-") as tmp:
            work = Path(tmp)
            shutil.copytree(ROOT / "qc", work / "qc")
            shutil.copytree(ROOT / "tests", work / "tests")
            target = work / "target"
            target.mkdir()
            for name in ("qx", "quench"):
                (target / name).symlink_to(ROOT / "target" / name)

            rules = work / "qc" / "mix" / "rules.qc"
            source = rules.read_text()
            self.assertIn("x+0 => x", source)
            source = source.replace("x+0 => x", f"{bad_rule} => x", 1)
            rules.write_text(source)

            driver = target / "check-proofs.qc"
            driver.write_text(
                '(use "print/linux-live.qc") '
                '(use "../tests/check-proofs.qc")\n'
            )
            binary = target / "check-proofs"
            subprocess.run(
                [str(target / "qx"), "../target/check-proofs.qc", "target/check-proofs"],
                cwd=work,
                check=True,
                capture_output=True,
                text=True,
            )
            result = subprocess.run(
                [str(binary), "../tests/proofs.qc"],
                cwd=work,
                capture_output=True,
                text=True,
            )
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("identity: too few samples meet it", result.stderr)

    def test_invalid_operation_does_not_count_as_sample(self) -> None:
        self.check_rejected_rule("x/0")

    def test_invalid_shift_does_not_count_as_sample(self) -> None:
        self.check_rejected_rule("x<<64")


if __name__ == "__main__":
    unittest.main()
