"""The syntax census must follow parsed source, including when evidence disappears."""
from pathlib import Path
import sys
import unittest

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "bench"))
import lua_grammar as grammar
import lua_programs


class Syntax(unittest.TestCase):
    def test_generated_matrix(self):
        cases = []
        for seed in range(49):
            source = lua_programs.program(seed, 'apps', generator='v2')
            cases.append(dict(seed=seed, grammar=grammar.coverage(source)))
        report = grammar.ledger(cases)
        self.assertEqual(report['syntax']['total'], 113)
        self.assertEqual(report['lexical']['total'], 17)
        for category in report.values():
            self.assertFalse(category['missing'])
        without_goto = [c for c in cases if 'stat/goto' not in c['grammar']['syntax']]
        self.assertTrue(without_goto)
        self.assertIn('stat/goto', grammar.ledger(without_goto)['syntax']['missing'])

    def test_no_quoted_or_commented_witnesses(self):
        seen = grammar.coverage("""-- goto hidden
local s = 'function t:f() while true do break end end'
local code = [=[x = 0x1.8p-4 ~ y]=]
--[==[local z <close> = f()]==]
return s, code""")
        self.assertTrue({'stat/local', 'exp/string', 'retstat/values'} <= set(seen['syntax']))
        self.assertTrue({'comment/short', 'comment/long', 'LiteralString/long'} <= set(seen['lexical']))
        self.assertFalse({'stat/goto', 'stat/function', 'stat/while', 'binop/~',
                          'stat/break', 'attrib/close'} & set(seen['syntax']))
        self.assertNotIn('Numeral/hex', seen['lexical'])

    def test_context_matters(self):
        a = grammar.coverage('x = -a + ~b; f("s")')['syntax']
        b = grammar.coverage("x = a - b ~ c; f 's'")['syntax']
        for key in ('unop/-', 'unop/~', 'args/explist'):
            self.assertIn(key, a)
            self.assertNotIn(key, b)
        for key in ('binop/-', 'binop/~', 'args/string'):
            self.assertIn(key, b)
            self.assertNotIn(key, a)
        self.assertNotIn('prefixexp/call', a)
        self.assertNotIn('stat/;', grammar.coverage('return 1;')['syntax'])
        self.assertNotIn('exp/tableconstructor', grammar.coverage('f {}')['syntax'])
        self.assertIn('exp/tableconstructor', grammar.coverage('f({})')['syntax'])

    def test_invalid_or_truncated_input_fails(self):
        for source in ('if x then return', 'local a =', 'x = f(1', 'return 3; x = 1'):
            with self.subTest(source=source), self.assertRaises(ValueError):
                grammar.coverage(source)


if __name__ == '__main__':
    unittest.main()
