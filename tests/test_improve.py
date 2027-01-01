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
    def test_measure_checks_exact_startup_bytes(self):
        with tempfile.TemporaryDirectory() as directory:
            where = Path(directory)
            (where / "target").mkdir()
            for name in ("quench", "measure-js"):
                (where / "target" / name).touch()
            extra_space = subprocess.CompletedProcess([], 0, stdout=b"1 \n")
            with patch.object(improve, "run", return_value=extra_space), patch.object(
                improve, "callgrind", return_value=100
            ):
                with self.assertRaisesRegex(RuntimeError, "output mismatch"):
                    improve.measure(where, "js")

    def test_holdout_rejects_no_extra_work(self):
        with tempfile.TemporaryDirectory() as directory:
            where = Path(directory)
            (where / "target").mkdir()
            with patch.object(improve, "run"), patch.object(
                improve, "check_output"
            ), patch.object(improve, "callgrind", return_value=100):
                with self.assertRaisesRegex(RuntimeError, "invalid holdout counts"):
                    improve.holdout(where)

    def test_startup_and_holdout_only_guard_the_score(self):
        def costs(size=100, startup=100, rss=100):
            return {
                "quench_bytes": size,
                "aot_bytes": {"js": 100},
                "aot_build_instructions": {"js": 100},
                "fixture_instructions": {"js/aot": 100},
                "peak_rss_kib": {"js/aot": 100},
                "startup_instructions": {"js/aot": startup},
                "startup_peak_rss_kib": {"js/aot": rss},
            }

        for sample, delta, expected in (
            (costs(startup=50), None, "measured-rejected"),
            (costs(size=90, startup=102), None, "measured-rejected"),
            (costs(size=90, rss=106), None, "measured-rejected"),
            (costs(size=90), 102, "measured-rejected"),
            (costs(size=90, rss=104), 101, "review-ready"),
        ):
            with self.subTest(
                sample=sample, delta=delta
            ), tempfile.TemporaryDirectory() as d:
                state = {
                    "baseline": dict(costs(), holdout_delta={"js/aot": 100}),
                    "active": {"id": "abc", "rule": "x + 0 => x", "measures": sample},
                    "proposals": [],
                    "results": [],
                }
                with patch.object(improve, "WORK", Path(d)):
                    improve.evaluate_candidate(state, "abc", sample, "base")
                    if delta is not None:
                        self.assertEqual(state["phase"], "candidate-holdout")
                        self.assertFalse(state["proposals"])
                        with patch.object(
                            improve, "holdout", return_value={"js/aot": delta}
                        ):
                            improve.step(state, ROOT / "target/qx", "base")
                    self.assertEqual(state["results"][0]["status"], expected)
                    self.assertEqual(
                        "best_candidate" in state, expected == "review-ready"
                    )

    def test_patch_is_one_rule_and_does_not_edit_source(self):
        before = (ROOT / improve.RULES).read_text()
        patch_text = improve.patch_text("x + 0 => x")
        self.assertIn("+x + 0 => x", patch_text)
        self.assertEqual((ROOT / improve.RULES).read_text(), before)

    def test_verify_rejects_whitespace_and_requires_fixture_newlines(self):
        for _, expected, _ in improve.FIX.values():
            self.assertTrue((ROOT / expected).read_bytes().endswith(b"\n"))

        with tempfile.TemporaryDirectory() as directory:
            where = Path(directory)
            (where / "target").mkdir()
            (where / "tests").mkdir()
            (where / "tests/cells.lua").write_text("print('expected')\n")
            (where / "tests/cells.txt").write_bytes(b"expected\n")
            (where / "tests/call-effects.js").write_text("console.log('expected')\n")
            (where / "tests/call-effects.txt").write_bytes(b"expected\n")
            q = where / "target/quench"

            def run_with_extra_space(argv, cwd, timeout=30, *, text=True):
                if argv[0] == q and argv[1] == "--no-jit":
                    return subprocess.CompletedProcess(
                        argv, 0, stdout=b"expected \n", stderr=b""
                    )
                return subprocess.CompletedProcess(
                    argv, 0, stdout="" if text else b"", stderr="" if text else b""
                )

            with patch.object(improve, "run", side_effect=run_with_extra_space):
                with self.assertRaisesRegex(RuntimeError, "output mismatch"):
                    improve.verify(where)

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

    def test_callgrind_uses_staged_cwd_and_shared_deadline(self):
        old_deadline = improve.DEADLINE
        cwd = Path("/tmp/staged-cwd")
        improve.DEADLINE = time.monotonic() + 30
        try:
            result = subprocess.CompletedProcess(
                ["valgrind"], 0, stdout="", stderr="Collected : 73\n"
            )
            with patch.object(improve, "run_callgrind", return_value=result) as call:
                self.assertEqual(improve.callgrind(["program"], cwd), 73)
            self.assertEqual(call.call_args.kwargs["cwd"], cwd)
            self.assertEqual(call.call_args.kwargs["timeout"], 20)

            with patch.object(
                improve,
                "run_callgrind",
                side_effect=subprocess.TimeoutExpired(["valgrind"], 20),
            ):
                improve.DEADLINE = time.monotonic() + 30
                with self.assertRaisesRegex(
                    improve.CallgrindMeasurementTimeout, "timed out after 20"
                ):
                    improve.callgrind(["program"], cwd)

            with patch.object(
                improve,
                "run_callgrind",
                side_effect=subprocess.TimeoutExpired(["valgrind"], 0.01),
            ):
                improve.DEADLINE = time.monotonic() + 0.01
                with self.assertRaises(subprocess.TimeoutExpired):
                    improve.callgrind(["program"], cwd)
        finally:
            improve.DEADLINE = old_deadline

    def test_short_deadline_can_start_a_bounded_command(self):
        old_deadline = improve.DEADLINE
        improve.DEADLINE = time.monotonic() + 0.5
        try:
            completed = subprocess.CompletedProcess(
                ["command"], 0, stdout="ok", stderr=""
            )
            with patch.object(improve.subprocess, "run", return_value=completed) as run:
                self.assertEqual(improve.run(["command"], ROOT).stdout, "ok")
            self.assertGreater(run.call_args.kwargs["timeout"], 0)
            self.assertLess(run.call_args.kwargs["timeout"], 0.5)
        finally:
            improve.DEADLINE = old_deadline

    def test_callgrind_job_timeout_is_recorded_separately_from_deadline(self):
        with tempfile.TemporaryDirectory() as directory:
            old_work, old_deadline = improve.WORK, improve.DEADLINE
            improve.WORK = Path(directory)
            improve.DEADLINE = time.monotonic() + 30
            state = {
                "phase": "candidate-measure-js",
                "active": {"id": "abc123", "rule": "x + 0 => x"},
                "results": [],
            }
            try:
                with patch.object(
                    improve,
                    "measure",
                    side_effect=improve.CallgrindMeasurementTimeout(
                        "Callgrind measurement timed out after 20s"
                    ),
                ):
                    message = improve.step(state, ROOT / "target/qx", "base")
                self.assertEqual(state["phase"], "candidate-next")
                self.assertIn("Callgrind measurement timed out", message)
                self.assertIn("Callgrind measurement timed out", state["results"][0]["error"])
            finally:
                improve.WORK, improve.DEADLINE = old_work, old_deadline


if __name__ == "__main__":
    unittest.main()
