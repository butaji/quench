"""Regression tests for runtime core symbol admission in primitive traces."""
import collections
import contextlib
import io
import unittest

import primitive_trace


class CoreCostTests(unittest.TestCase):
    def costs(self, symbols):
        return primitive_trace.core_costs([
            (0, collections.Counter()),
            (1, collections.Counter(symbols)),
        ])

    def test_lane_entry_remains_accepted(self):
        costs = self.costs({
            "<quench_runtime::vm::dispatch_fast::run>": 12,
        })
        self.assertTrue(any("dispatch_fast" in name for name in costs))

    def test_closed_entry_accepts_without_lane_symbol(self):
        costs = self.costs({
            "<quench_runtime::staged::scalar_realm::closed::ClosedProgram>::execute::<Host>": 12,
            "<quench_runtime::staged::induction::UnitPrefix>::sum": 5,
        })
        self.assertTrue(any("ClosedProgram>::execute" in name for name in costs))
        output = io.StringIO()
        with contextlib.redirect_stdout(output):
            primitive_trace.require_shared({"js": costs, "lua": costs}, "UnitPrefix>::sum")
        self.assertIn("Shared", output.getvalue())

    def test_closed_lua_execute_accepts_without_lane_or_shared_vm_symbol(self):
        costs = self.costs({
            "<quench_runtime::staged::scalar_realm::closed::ClosedProgram>::execute_lua::<LuaHost>": 12,
            "<quench_runtime::staged::induction::UnitPrefix>::sum": 5,
        })
        self.assertTrue(any("ClosedProgram>::execute_lua" in name for name in costs))

    def test_closed_run_entry_accepts_positive_run_cost(self):
        costs = self.costs({
            "<quench_runtime::staged::scalar_realm::closed::ClosedProgram>::run::<Host>": 12,
        })
        self.assertTrue(any("ClosedProgram>::run" in name for name in costs))

    def test_typed_closed_bare_receiver_accepts_lua_entry(self):
        costs = self.costs({
            "<quench_runtime::staged::scalar_realm::closed::ClosedProgram<quench_runtime::staged::scalar_realm::closed::Bare>>::execute_lua::<LuaHost>": 12,
        })
        self.assertTrue(any("ClosedProgram<" in name and "execute_lua" in name for name in costs))

    def test_typed_closed_module_receiver_accepts_execute_entry(self):
        costs = self.costs({
            "<quench_runtime::staged::scalar_realm::closed::ClosedProgram<quench_runtime::staged::scalar_realm::closed::Module>>::execute::<Host>": 12,
        })
        self.assertTrue(any("ClosedProgram<" in name and "execute" in name for name in costs))

    def test_typed_closed_unrelated_receiver_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "no lane or closed-runner entry"):
            self.costs({
                "<quench_runtime::staged::scalar_realm::closed::ClosedProgram<Other>>::execute::<Host>": 12,
            })

    def test_closed_program_outside_scalar_realm_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "no lane or closed-runner entry"):
            self.costs({
                "<quench_runtime::other::closed::ClosedProgram<quench_runtime::other::closed::Bare>>::run::<Host>": 12,
            })

    def test_zero_cost_closed_lua_execute_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "no lane or closed-runner entry"):
            self.costs({
                "<quench_runtime::staged::scalar_realm::closed::ClosedProgram>::execute_lua::<LuaHost>": 0,
            })

    def test_runtime_symbol_without_entry_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "no lane or closed-runner entry"):
            self.costs({
                "<quench_runtime::staged::induction::UnitPrefix>::sum": 5,
            })

    def test_zero_cost_closed_entry_is_rejected(self):
        with self.assertRaisesRegex(ValueError, "no lane or closed-runner entry"):
            self.costs({
                "<quench_runtime::staged::scalar_realm::closed::ClosedProgram>::execute::<Host>": 0,
            })


if __name__ == "__main__":
    unittest.main()
