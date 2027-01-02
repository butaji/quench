"""Policy tuning, paired replay and publication gates without a compiler build."""
import json
from pathlib import Path
import sys
import tempfile
import time
from types import SimpleNamespace
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bench"))
import instant_fix as fix
from instant import STAGE_SECONDS


def samples():
    def rows(start, work, rss):
        return [dict(startup_ns=start, setup_ns=start + 20, full_ns=start + 20 + work,
                     peak_kib=rss) for _ in range(9)]
    return {"aot": rows(100, 1000, 300), "clang": rows(200, 1000, 600),
            "candidate": rows(100, 600, 300), "updated_llvm": rows(200, 1000, 600)}


class Gates(unittest.TestCase):
    def test_each_regression_vetoes(self):
        for field in ("startup_ns", "full_ns", "peak_kib"):
            s = samples()
            for row in s["candidate"]:
                row[field] *= 2
            self.assertIn("regression", fix.gate(s, 10, ["throughput"])[1])
        self.assertIsNone(fix.gate(samples(), 10, ["throughput"])[1])

    def test_weak_or_irrelevant_wins(self):
        s = samples()
        self.assertTrue(fix.gate(s, 10, ["memory"])[1])
        s["candidate"][:3] = s["aot"][:3]
        self.assertTrue(fix.gate(s, 10, ["throughput"])[1])
        for row in s["candidate"]:
            row["full_ns"] = row["setup_ns"]
        self.assertIn("unmeasurable", fix.gate(s, 10, ["throughput"])[1])

    def test_miss_requires_paired_support(self):
        report = dict(samples=samples(), metrics=fix.against.assess(samples(), 10))
        self.assertEqual(fix.confirmed(report), ["throughput"])
        report["metrics"]["throughput"]["pairs_met"] = 2
        self.assertFalse(fix.confirmed(report))


class Trial(unittest.TestCase):
    def setUp(self):
        room = tempfile.TemporaryDirectory()
        self.addCleanup(room.cleanup)
        self.root = Path(room.name)
        self.case = self.root / "9"
        self.case.mkdir()
        self.tree = self.root / "instant-fixes/9"
        self.args = SimpleNamespace(out=self.root, trials=9, generator="v2", clang="clang",
                                    quench=self.root / "quench", printer=self.root / "printer")
        for path in [self.args.quench, self.args.printer, self.case / "program.lua",
                     self.case / "aot", self.case / "clang"]:
            path.write_text(path.name)
        event = fix.lacks.EVENT.pack(11, fix.lacks.NONE, 0, 7, 0)
        (self.case / "aot.blocks").write_bytes(event * 3)
        hashes = dict(source=fix.digest(self.case / "program.lua"), quench=fix.digest(self.args.quench),
                      printer=fix.digest(self.args.printer))
        fix.save(self.case / "times.json", dict(samples=samples(), metrics=fix.against.assess(samples(), 10),
                                               sha256=hashes, seed=9, rounds=10))
        self.data = samples()
        self.mode_step = 5
        self.actions = []
        def mock(module, name, function):
            override = patch.object(module, name, side_effect=function)
            self.addCleanup(override.stop)
            return override.start()

        def bootstrap(tree, driver):
            (tree / "target").mkdir(exist_ok=True)
            (tree / "target/qx").write_text("qx")

        def run(*cmd):
            self.actions.append(str(cmd[0]))
            Path(cmd[-1]).write_text("trial")

        def measure(args, images, source, rounds):
            self.actions.append(list(images))
            if args.generator == "portable":
                result = {}
                for key in images:
                    mode, role = key.split(".")
                    samples = self.data[{"quench": "aot", "reference": "clang"}.get(role, role)]
                    bonus = fix.against.LANES.index(mode) * self.mode_step if role == "candidate" else 0
                    result[key] = [{k: v if k == "setup_ns" else v-bonus for k, v in row.items()} for row in samples]
                return result
            return {key: self.data[key] for key in images}

        self.fingerprint = mock(fix.improve, "fingerprint", lambda path: "initial")
        mock(fix.improve, "build_qx", bootstrap)
        self.build = mock(fix.improve, "build_quench", lambda tree: (tree / "target/quench").write_text("new"))
        self.verify = mock(fix.improve, "verify", lambda tree: self.actions.append("proofs"))
        mock(fix.improve, "check_output", lambda *a: self.actions.append("loop-close"))
        mock(fix.improve, "run", lambda cmd, *a: run(*cmd))
        mock(fix.against, "run", run)
        mock(fix.against, "measure", measure)

    def attempt(self, seconds=STAGE_SECONDS):
        return fix.attempt(self.args, self.case, 9, 0, time.monotonic() + seconds)

    def portable(self):
        self.args.generator = "portable"
        self.args.lua55, self.args.luajit = "lua55", "luajit"
        report = json.loads((self.case / "times.json").read_text())
        report["metrics"] = {k: v for lane in fix.against.LANES
                             for k, v in fix.against.assess(samples(), 10, lane).items()}
        fix.save(self.case / "times.json", report)

    def test_mode_tie_vetoes_nine_external_wins(self):
        self.portable()
        self.mode_step = 0
        trial = self.attempt()
        self.assertEqual(trial["status"], "unchanged")
        metrics = trial["metrics"]
        self.assertEqual(metrics["DEF>NOJ.startup"]["status"], "tie")
        self.assertTrue(all(m["status"] == "pass" for k, m in metrics.items() if ">" not in k))

    def test_portable_requires_nine_wins_and_six_order_checks(self):
        self.portable()
        trial = self.attempt()
        self.assertEqual(trial["status"], "accepted")
        self.assertEqual(len(trial["metrics"]), 15)
        trial["metrics"].pop("DEF.memory")
        self.assertEqual(fix.against.unmet(trial["metrics"], "portable"), ["DEF.memory"])
        multi = {fix.against.qualify(lane, k): v for lane in fix.against.LANES for k, v in samples().items()}
        multi["NOJ.candidate"][0]["peak_kib"] = 400
        for row in multi["DEF.candidate"]:
            row["peak_kib"] = 400
        _, reason = fix.gate(multi, 10, ["AOT.throughput"], fix.against.LANES)
        self.assertEqual(reason, "DEF.memory regression")

    def test_second_proposal_uses_distinct_budget_and_preserves_first(self):
        self.data["candidate"] = self.data["aot"]
        first = self.attempt()
        self.assertEqual(first["status"], "unchanged")
        self.args.trial = 2
        second = self.attempt()
        self.assertEqual(second["status"], "unchanged")
        self.assertNotEqual(first["choice"], second["choice"])
        self.assertEqual(json.loads((self.tree / "state.json").read_text())["choice"], first["choice"])

    def test_resume_and_publish_matching_pair(self):
        self.assertEqual(self.attempt(1)["status"], "pending")
        trial = self.attempt()
        self.assertEqual(trial["status"], "accepted")
        self.assertEqual(trial["choice"]["key"], "MOST-OPEN")
        self.assertEqual(trial["choice"]["questions"], 3)
        self.assertIn("proofs", self.actions)
        self.assertIn(["aot", "candidate"], self.actions)
        self.assertIn(["aot", "candidate", "clang", "updated_llvm"], self.actions)
        for name in ("quench", "printer"):
            self.assertEqual(fix.digest(Path(trial[name])), trial["drivers"][name])
        self.assertIn(trial["printer"], self.actions)
        self.assertNotEqual((self.tree / fix.POLICY).read_text(), (fix.ROOT / fix.POLICY).read_text())

    def test_resumed_session_inherits_previous_policy(self):
        winner = self.attempt()
        self.assertEqual(winner["status"], "accepted")
        self.args.resume = self.root
        self.args.out = self.root / "resumed"
        self.args.quench = Path(winner["quench"])
        self.args.printer = Path(winner["printer"])
        report = json.loads((self.case / "times.json").read_text())
        report["sha256"].update(winner["drivers"])
        fix.save(self.case / "times.json", report)
        with (self.case / "aot.blocks").open("ab") as trace:
            trace.write(fix.lacks.EVENT.pack(11, fix.lacks.NONE, 0, 6, 0))
        next_trial = self.attempt(1)
        self.assertEqual(next_trial["choice"]["key"], "MOST-LOOP-ROWS")
        self.assertEqual(next_trial["parent"], str(self.tree))
        new_policy = (self.args.out / "instant-fixes/9" / fix.POLICY).read_text()
        self.assertIn(f"(def MOST-OPEN {winner['choice']['new']})", new_policy)

    def test_recent_budget_is_rotated(self):
        prior = self.root / "instant-fixes/8/state.json"
        prior.parent.mkdir(parents=True)
        first = next(fix.proposals((fix.ROOT / fix.POLICY).read_text(),
                                   fix.Counter({"call": 3}), ["throughput"]))
        fix.save(prior, dict(base=fix.digest(self.args.quench), choice=first))
        trial = self.attempt(1)
        self.assertNotEqual(first["new"], trial["choice"]["new"])

    def test_rejection_sticks_and_compacts(self):
        self.args.compact = True
        self.data["candidate"] = self.data["aot"]
        trial = self.attempt()
        self.assertEqual(trial["status"], "unchanged")
        self.assertFalse((self.tree / "target").exists())
        self.assertTrue((self.tree / "candidate.patch").exists())
        self.assertTrue((self.tree / "replay.json").exists())
        old = self.actions.copy()
        self.assertEqual(self.attempt(), trial)
        self.assertEqual(self.actions, old)

    def test_identical_machine_code_skips_timing(self):
        (self.case / "aot").write_text("trial")
        trial = self.attempt()
        self.assertEqual(trial["status"], "unchanged")
        self.assertIn("no machine code change", trial["reason"])
        self.assertFalse((self.tree / "replay.json").exists())
        self.assertFalse((self.tree.parent / "rejected.json").exists())

    def test_compile_ceiling_excludes_policy_for_baseline(self):
        self.build.side_effect = RuntimeError("driver failed with exit 1: too many registers")
        for seed in (9, 10, 11):
            report = json.loads((self.case / "times.json").read_text())
            report["seed"] = seed
            fix.save(self.case / "times.json", report)
            trial = fix.attempt(self.args, self.case, seed, 0, time.monotonic() + STAGE_SECONDS)
            self.assertEqual(trial["status"], "unchanged")
        self.assertEqual(self.build.call_count, 2)
        self.assertIn("exhausted", trial["reason"])
        self.assertEqual(len(fix.rejected(self.tree)), 2)

    def test_local_edit_aborts_without_overwrite(self):
        self.attempt(1)
        edited = self.tree / fix.POLICY
        edited.write_text("new user edit")
        self.assertEqual(self.attempt()["status"], "error")
        self.assertEqual(edited.read_text(), "new user edit")
        self.assertEqual(self.actions, [])

    def test_changed_placement_profile_cancels(self):
        self.attempt(1)
        profile = self.tree / "qc/quench/usual.txt"
        profile.write_text("new placement data")
        self.assertEqual(self.attempt()["status"], "error")
        self.assertEqual(profile.read_text(), "new placement data")
        self.assertFalse(self.actions)

    def test_changed_workspace_cancels(self):
        self.attempt(1)
        self.fingerprint.side_effect = lambda path: "different"
        self.assertEqual(self.attempt()["status"], "error")
        self.assertFalse(self.actions)

    def test_interrupted_proof_cannot_publish(self):
        self.verify.side_effect = KeyboardInterrupt
        with self.assertRaises(KeyboardInterrupt):
            self.attempt()
        state = json.loads((self.tree / "state.json").read_text())
        self.assertEqual(state["phase"], "proofs")
        self.assertEqual(state["status"], "pending")
        self.assertNotIn("printer", state)
        self.verify.side_effect = RuntimeError("failed Jones")
        self.assertEqual(self.attempt()["status"], "error")
        self.assertFalse((self.tree / "target/quench-llvm").exists())

    def test_partial_improvement_cannot_publish(self):
        # Candidate beats incumbent by 1.67x, but matching LLVM narrowed
        # the gap to 1.05x. An absolute gain does not meet the target.
        for row in self.data["updated_llvm"]:
            row["full_ns"] = row["setup_ns"] + 630
        trial = self.attempt()
        self.assertEqual(trial["status"], "unchanged")
        self.assertIn("unconfirmed targets", trial["reason"])
        self.assertEqual(trial["metrics"]["throughput"]["status"], "miss")
        self.assertNotIn("printer", trial)

    def test_missing_paired_support_cannot_publish(self):
        for row in self.data["updated_llvm"][:2]:
            row["full_ns"] = row["setup_ns"] + 600
        trial = self.attempt()
        self.assertEqual(trial["status"], "unchanged")
        self.assertEqual(trial["metrics"]["throughput"]["status"], "inconclusive")
        self.assertNotIn("printer", trial)

    def test_slower_reference_cannot_win(self):
        for row in self.data["updated_llvm"]:
            row["full_ns"] *= 2
        trial = self.attempt()
        self.assertEqual(trial["status"], "unchanged")
        self.assertIn("LLVM throughput regression", trial["reason"])


if __name__ == "__main__":
    unittest.main()
