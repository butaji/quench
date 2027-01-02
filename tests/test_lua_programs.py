"""Coverage, replay and bounded execution of the Lua differential workloads."""

import hashlib
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest

root = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(root / "bench"))
import lua_programs as lua


class LuaPrograms(unittest.TestCase):
    def test_legacy_replays(self):
        sources = "".join(lua.program(seed) for seed in range(5770, 5780))
        self.assertEqual(hashlib.sha256(sources.encode()).hexdigest(),
                         "d34cc268162cc54e93a848604d87bd507232e2971619dc388360be42c784d3a4")

    def test_v1_corpus_keeps_its_seeds(self):
        sources = "".join(lua.program(seed, "apps", generator="v1") for seed in range(49))
        self.assertEqual(hashlib.sha256(sources.encode()).hexdigest(),
                         "631762c5a88547867ee790a8232fb5dc492527a6a95886045b3c5eaabc83a156")

    def test_v2_corpus_keeps_its_seeds(self):
        sources = "".join(lua.program(seed, "apps", generator="v2") for seed in range(49))
        self.assertEqual(hashlib.sha256(sources.encode()).hexdigest(),
                         "a2f5e6b561548ed7e636dc34688f65082fccab6eba11ba9d543d453e81f654ad")

    def test_portable_apps(self):
        corpus = hashlib.sha256()
        for seed in range(lua.MATRIX_SIZE):
            case = lua.coverage(seed, "apps", generator="portable")
            full = lua.coverage(seed, "apps", generator="v2")
            for key in ("size", "complexity", "pressure", "functions", "cells"):
                self.assertEqual(case[key], full[key])
            self.assertEqual(len(set(case["features"])), 1 + lua.LEVELS.index(case["complexity"]))
            source = lua.render(seed, case)
            self.assertEqual(source, lua.program(seed, "apps", case["size"], case["complexity"], "portable"))
            self.assertNotRegex(source, r"<const>|<close>|[&|~]|//|>>|<<|_VERSION|\bjit\b")
            corpus.update(source.encode())
        self.assertEqual(corpus.hexdigest(), "5af3bbe0c26c81e55ba725e47b0f3011314b22b8958015e062d2e724ced91607")

    @unittest.skipUnless(shutil.which("lua5.5") and shutil.which("luajit"), "needs Lua 5.5 and LuaJIT")
    def test_same_source_on_portable_runtimes(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "app.lua"
            for seed in (0, 37, 48):
                source.write_text(lua.program(seed, "apps", generator="portable"))
                for trips in ("0", "-1", "17"):
                    puc, jit = (subprocess.check_output([engine, source, trips], timeout=5)
                                for engine in ("lua5.5", "luajit"))
                    self.assertEqual(puc, jit, (seed, trips))

    def test_pressure_grid_and_motifs(self):
        import lua_pressure
        for cell in range(49):
            bands = {lua.coverage(cell + 49 * i, "apps", generator="v2")["pressure"]["band"]
                     for i in range(8)}
            self.assertEqual(bands, set(lua_pressure.BANDS))
        samples = [lua_pressure.profile(seed) for seed in range(49)]
        for key, count in (("AWFY", 3), ("V8-v7", 3), ("JetStream", 2)):
            self.assertEqual(len({p["motifs"][key] for p in samples}), count)
        for key in ("placement", "distribution"):
            self.assertEqual(len({p[key] for p in samples}), 3)
        for band, keys in (("HLL", {"records"}), ("LLH", {"ticks"}),
                           ("LHL", {"nodes", "burst", "interval", "retained"})):
            low, high = lua_pressure.profile(1, "LLL"), lua_pressure.profile(1, band)
            self.assertEqual({k for k in low if high[k] != low[k]}, keys | {"band"})

    @unittest.skipUnless(shutil.which("lua5.4"), "needs Lua 5.4")
    def test_pressure_profiles_execute(self):
        import lua_pressure
        with tempfile.TemporaryDirectory() as tmp:
            path = Path(tmp) / "pressure.lua"
            for band in lua_pressure.BANDS:
                args = (0, "apps", "XS", "XS", "v2", band)
                source = lua.program(*args)
                self.assertEqual(source, lua.program(*args))
                path.write_text(source)
                values = [int(subprocess.check_output(["lua5.4", path, str(n)], timeout=5))
                          for n in (0, -1, 19)]
                self.assertTrue(all(0 <= v < 65536 for v in values))
                self.assertEqual(len(set(values)), 3)

    def test_app_matrix(self):
        levels = ("XS", "S", "M", "L", "XL", "XXL", "XXXL")
        for start in (-19, 0, 215453):
            cells = set()
            for seed in range(start, start + 49):
                case = lua.coverage(seed, "apps")
                pair = case["size"], case["complexity"]
                self.assertEqual(pair, (levels[seed % 7], levels[seed // 7 % 7]))
                self.assertEqual(case, lua.coverage(seed, "apps", *pair))
                self.assertEqual(len(case["features"]), levels.index(pair[1]) + 2)
                cells.add(pair)
            self.assertEqual(len(cells), 49)

    def test_app_replay_and_structure(self):
        for complexity in lua.LEVELS:
            last = 0
            for size in lua.LEVELS:
                source = lua.program(307, "apps", size, complexity)
                self.assertGreater(len(source), last)
                last = len(source)
                self.assertIn("<const>", source)
                self.assertNotEqual(source, lua.program(308, "apps", size, complexity))
                self.assertEqual(source, lua.program(307, "apps", size, complexity))
        source = lua.program(1, "apps", "XS", "XXXL")
        self.assertIn("filters[last.channel]", source)
        self.assertIn("history[index & 7]", source)

    @unittest.skipUnless(shutil.which("lua5.4"), "needs Lua 5.4")
    def test_all_apps_execute(self):
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "app.lua"
            for seed in range(49):
                with self.subTest(seed=seed):
                    source.write_text(lua.program(seed, "apps"))
                    output = subprocess.check_output(["lua5.4", source, "19"], timeout=3)
                    self.assertIn(int(output), range(65536))

    def test_rotation(self):
        for start in (-17, 0, 1234567):
            cases = [lua.coverage(start + i, "mixed") for i in range(8)]
            self.assertEqual({(c["size"], c["complexity"]) for c in cases},
                             {(s, c) for s in lua.SIZES for c in ("simple", "complex")})
        for size in lua.SIZES:
            cases = [lua.coverage(i, "mixed", size, "complex")
                     for i in range(len(lua.COMPLEX) + len(lua.APPLICATIONS))]
            self.assertEqual({c["features"][1] for c in cases},
                             set(lua.COMPLEX) | set(lua.APPLICATIONS))
            for case in cases:
                self.assertEqual(len(case["features"]), len(set(case["features"])))

    def test_scale_and_replay(self):
        for complexity in ("simple", "complex"):
            lengths, rounds = [], []
            for size in lua.SIZES:
                args = (734291, "mixed", size, complexity)
                source = lua.program(*args)
                self.assertEqual(source, lua.program(*args))
                self.assertNotEqual(source, lua.program(734292, *args[1:]))
                self.assertEqual(source.count("local function stage"), lua.coverage(*args)["functions"])
                lengths.append(len(source))
                rounds.append(lua.recommended_rounds(*args))
            self.assertEqual(lengths, sorted(set(lengths)))
            self.assertGreater(lengths[-1], 32_000)
            self.assertEqual(rounds, sorted(set(rounds), reverse=True))
            self.assertGreater(rounds[-1], 0)

    def test_stress_source_with_small_heap(self):
        args = (42, "stress", "small", "simple")
        case = lua.coverage(*args)
        self.assertEqual(case["cells"], 0)
        self.assertGreater(len(lua.program(*args)), 300000)
        self.assertEqual(case["functions"] * case["statements_per_function"], 1024)

        self.assertIn("assert(load(", lua.program(20, "stress", "small", "complex"))

    def test_version_specific_syntax(self):
        for i, word in enumerate(("<close>", "coroutine.close")):
            source = lua.program(i, "lua54", "small", "complex")
            self.assertIn("<const>", source)
            self.assertIn(word, source)
            self.assertNotIn(word, lua.program(i, "mixed", "small", "complex"))

    def test_reference(self):
        reference = shutil.which("lua5.4") or shutil.which("texlua")
        if not reference:
            self.skipTest("need a reference Lua interpreter")
        suites = ["mixed", "lua54"] if shutil.which("lua5.4") else ["mixed"]
        with tempfile.TemporaryDirectory() as tmp:
            source = Path(tmp) / "case.lua"
            for suite in suites:
                # Seed 158 composes a negative dividend with a string pattern.
                for seed in [*range(len(lua.COMPLEX) + len(lua.APPLICATIONS)), 158]:
                    with self.subTest(suite=suite, seed=seed):
                        args = () if seed == 158 else ("small", "complex")
                        source.write_text(lua.program(seed, suite, *args))
                        output = subprocess.check_output([reference, source, "131"], timeout=3)
                        self.assertIn(int(output), range(65536))


if __name__ == "__main__":
    unittest.main()
