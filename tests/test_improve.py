import importlib.util
import shutil
import subprocess
import tempfile
import time
import unittest
from pathlib import Path
from unittest.mock import patch

ROOT = Path(__file__).resolve().parents[1]
SPEC = importlib.util.spec_from_file_location(
    "quench_improve", ROOT / "benches/improve.py"
)
improve = importlib.util.module_from_spec(SPEC)
SPEC.loader.exec_module(improve)


class ImproveTests(unittest.TestCase):
    def test_patch_is_one_rule_and_does_not_edit_source(self):
        before = (ROOT / improve.RULES).read_text()
        patch_text = improve.patch_text("x + 0 => x")
        self.assertIn("+x + 0 => x", patch_text)
        self.assertEqual((ROOT / improve.RULES).read_text(), before)

    def test_fingerprint_includes_bootstrap_contents(self):
        with tempfile.TemporaryDirectory() as directory:
            bootstrap = Path(directory) / "qx"
            bootstrap.write_bytes(b"bootstrap")
            first = improve.fingerprint(bootstrap)
            bootstrap.write_bytes(bootstrap.read_bytes() + b"changed")
            self.assertNotEqual(first, improve.fingerprint(bootstrap))

    def test_candidate_build_failure_is_recorded_and_advances(self):
        with tempfile.TemporaryDirectory() as directory:
            old_work, old_deadline = improve.WORK, improve.DEADLINE
            improve.WORK = Path(directory)
            improve.DEADLINE = time.monotonic() + 30
            state = {
                "phase": "candidate-quench",
                "active": {"id": "abc123", "rule": "x + 0 => x"},
                "results": [],
            }
            try:
                with patch.object(
                    improve, "build_quench", side_effect=RuntimeError("fixture failure")
                ):
                    message = improve.step(state, ROOT / "target/qx", "base")
                self.assertEqual(state["phase"], "candidate-next")
                self.assertEqual(state["results"][0]["phase"], "quench")
                self.assertIn("fixture failure", message)
                self.assertTrue((Path(directory) / "rejections/abc123.json").is_file())
            finally:
                improve.WORK, improve.DEADLINE = old_work, old_deadline

    def test_accepted_source_change_invalidates_saved_state(self):
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            for name in (
                "tests/jones.qc",
                "tests/proofs.qc",
                "tests/check-proofs.qc",
                "tests/cells.lua",
                "tests/cells.txt",
                "tests/call-effects.js",
                "tests/call-effects.txt",
                "benches/improve.py",
                "benches/peak.c",
                "bench/callgrind.py",
            ):
                path = temp / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("fixture")
            (temp / "qc").mkdir()
            source = temp / "qc/mix.qc"
            source.write_text("(def a 1)\n")
            bootstrap = temp / "qx"
            bootstrap.write_text("bootstrap")
            old_root, old_work = improve.root, improve.WORK
            improve.root, improve.WORK = temp, temp / "state"
            try:
                first_hash, first = improve.load_state(bootstrap, True)
                first["phase"] = "exhausted"
                improve.save(first)
                source.write_text("(def a 2)\n")
                second_hash, second = improve.load_state(bootstrap)
                self.assertNotEqual(first_hash, second_hash)
                self.assertEqual(second["phase"], "base-bootstrap")
            finally:
                improve.root, improve.WORK = old_root, old_work

    def test_saved_phase_resumes_without_rediscovery(self):
        with tempfile.TemporaryDirectory() as directory:
            temp = Path(directory)
            required = (
                "tests/jones.qc",
                "tests/proofs.qc",
                "tests/check-proofs.qc",
                "tests/cells.lua",
                "tests/cells.txt",
                "tests/call-effects.js",
                "tests/call-effects.txt",
                "benches/improve.py",
                "benches/peak.c",
                "bench/callgrind.py",
            )
            for name in required:
                path = temp / name
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text("fixture")
            (temp / "qc").mkdir()
            (temp / "qc/rule.qc").write_text("(def a 1)\n")
            bootstrap = temp / "qx"
            bootstrap.write_text("bootstrap")
            old_root, old_work = improve.root, improve.WORK
            improve.root, improve.WORK = temp, temp / "state"
            try:
                improve.load_state(bootstrap, True)
                state = improve.load_state(bootstrap)[1]
                state["phase"] = "candidate-quench"
                state["candidate_index"] = 2
                state["active"] = {"id": "ready", "rule": "x + 0 => x"}
                improve.save(state)
                resumed = improve.load_state(bootstrap)[1]
                self.assertEqual(resumed["phase"], "candidate-quench")
                self.assertEqual(resumed["candidate_index"], 2)
                self.assertEqual(resumed["active"]["id"], "ready")
            finally:
                improve.root, improve.WORK = old_root, old_work

    def test_deadline_timeout_keeps_candidate_pending(self):
        with tempfile.TemporaryDirectory() as directory:
            old_work, old_deadline = improve.WORK, improve.DEADLINE
            improve.WORK = Path(directory)
            improve.DEADLINE = time.monotonic() + 0.01
            state = {
                "phase": "candidate-quench",
                "active": {"id": "abc123", "rule": "x + 0 => x"},
                "results": [],
            }
            try:
                with patch.object(
                    improve,
                    "build_quench",
                    side_effect=subprocess.TimeoutExpired("qx", 1),
                ):
                    with self.assertRaises(subprocess.TimeoutExpired):
                        improve.step(state, ROOT / "target/qx", "base")
                self.assertEqual(state["phase"], "candidate-quench")
                self.assertNotIn("failure", state["active"])
            finally:
                improve.WORK, improve.DEADLINE = old_work, old_deadline


if __name__ == "__main__":
    unittest.main()
