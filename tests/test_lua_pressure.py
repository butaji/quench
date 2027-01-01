"""Check workload composition in the emitted Lua, independently of timing."""
from itertools import product
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / 'bench'))
import lua_pressure
import lua_programs

# Hold the first 392 programs fixed. Select the earliest later seed for
# each missing combination without consulting timings or compiler output.
SUPPLEMENT = (394, 485, 491, 493, 507, 625, 777, 958)
RANGES = {
    'records': (0, (3, 23), (600, 1400)),
    'nodes': (1, (32, 256), (164000, 320000)),
    'retained': (1, (3, 24), (128, 1024)),
    'burst': (1, (1, 2), (3, 9)),
    'interval': (1, (64, 256), (8, 48)),
    'ticks': (2, (1, 4), (48, 160)),
}


class Pressure(unittest.TestCase):
    def test_resource_ranges_and_independent_draws(self):
        for seed in range(392):
            ref = lua_pressure.profile(seed)
            for band in lua_pressure.BANDS:
                p = lua_pressure.profile(seed, band)
                for key in p.keys() - RANGES.keys() - {'band'}:
                    self.assertEqual(p[key], ref[key])
                for key, (axis, low, high) in RANGES.items():
                    bounds = low if band[axis] == 'L' else high
                    self.assertTrue(bounds[0] <= p[key] <= bounds[1])
                    if ref['band'][axis] == band[axis]:
                        self.assertEqual(p[key], ref[key])

    def test_combined_motifs(self):
        cells = set()
        extras = []
        for seed in range(SUPPLEMENT[-1]+1):
            p = lua_pressure.profile(seed)
            key = (p['band'], *p['motifs'].values())
            if seed >= 392:
                if key in cells:
                    continue
                extras.append(seed)
            cells.add(key)
            src = lua_programs.program(seed, 'apps', generator='v2')
            # Check which operations actually survived composition.
            decode = 'parse-fields' if 'v = v*10+c-48' in src else 'decode-runs'
            wire = src.split('local wire = "', 1)[1].split('"', 1)[0]
            self.assertEqual(wire.count(';') if decode == 'parse-fields' else len(wire)//2,
                             p['records'])
            if decode == 'decode-runs':
                self.assertIn('wire:byte(j+1)-48', src)
            if 'goal - score' in src:
                update = 'constraint-update'
            elif 'velocity + tick' in src:
                update = 'particle-step'
            else:
                self.assertIn('weights[nextNode] ~ score', src)
                update = 'sparse-walk'
            if 'tickets[slot] = tickets[1]' in src:
                dispatch = 'promote-task'
            elif 'local slot = 1 + (turn)' in src:
                dispatch = 'rotate-dispatch'
            else:
                self.assertIn('local slot = 1 + (score + turn)', src)
                dispatch = 'priority-dispatch'
            self.assertEqual(p['motifs'], {'JetStream': decode, 'AWFY': update, 'V8-v7': dispatch})
            self.assertIn(f"for j=1,{p['nodes']} do", src)
            self.assertIn(f"for tick=1,{p['ticks']} do", src)
            self.assertIn(f"for q=1,{p['burst']} do", src)
            self.assertIn(f"if (j-1) % {p['interval']} == 0 then", src)
            self.assertIn(f"for j=1,{p['retained']} do", src)
        self.assertEqual(tuple(extras), SUPPLEMENT)
        expected = product(lua_pressure.BANDS, ('parse-fields', 'decode-runs'),
                           ('constraint-update', 'particle-step', 'sparse-walk'),
                           ('rotate-dispatch', 'priority-dispatch', 'promote-task'))
        self.assertEqual(cells, set(expected))


if __name__ == '__main__':
    unittest.main()
