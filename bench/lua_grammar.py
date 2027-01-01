"""Seeded Lua 5.4 fragments and a source-based §9 syntax census."""
import random
import re

# Each route changes x. A scope confines its labels, locals and closures.
ROUTES = (
    """local total
total = x
local function add(v, ...)
  local first, second = ...
  return v + first, second;
end
local flip = function(...) return ... end
local a, b = add(total, K, flip(3))
a, b = b, a
x = (a * b) ~ total""",
    """local box = {inner = {}, [3]=K; 2,}
box.inner.sum = x
function box.inner:put(row) self.sum = self.sum + row[1] end
function box.read(text) return #text + box.inner.sum end
box.inner:put {box[3] * box[1]}
box[3] = box.read 'data'
x = box[3] + box.inner.sum""",
    """local j = 0
::again::
j = j + 1
if j < K then
  x = x ~ j
  goto again
elseif x == 0 then x = j
else x = x + j end
while true do
  x = x >> 1
  if x <= K then break end
end
repeat x = x + 1 until x >= K""",
    """local rows = {K, x, x // 3}
for j = 1, #rows do x = x + rows[j] end
for j = K, 1, -1 do x = x ~ (j << 1) end
for j, value in ipairs(rows) do x = x + (value | j) end""",
    """local mod <const>, active = K, false
local function finish(t) x = (x + t.v) % 65521 end
do
  local item <close> = setmetatable({v=mod}, {__close=finish})
  active = not active
end
if active and x ~= nil then x = ~x end""",
    r"""-- line comment
--[=[ long comment ]=]
local a = "A\x42\067\u{44}\z  E\n"
local b = [=[status]=] .. 'row'
local scale = 0x1.8p+1 + 1.5e1 + 0.5
x = x + ((#a + #b + K) * 0xF) + math.floor((scale / 2) ^ 2)""",
    """local bump
function bump()
  x = x + K
  return;
end
bump();
local function sign(v)
  if v > K then return -v end
  return v or 0
end
x = (sign)(x)""",
)


def fragment(seed):
    """Run once, including on a zero-trip launch. No dependency on loop state."""
    rng = random.Random(seed ^ 0x5454)
    routes = [(seed + seed // len(ROUTES)) % len(ROUTES), *rng.sample(range(len(ROUTES)), rng.randrange(3))]
    rng.shuffle(routes)
    blocks = []

    def tree(depth):
        if not depth or rng.randrange(4) == 0:
            return rng.choice(('x', str(rng.randrange(1, 256))))
        op = rng.choice(('+', '-', '*', '~', '|', '&'))
        return f'({tree(depth-1)} {op} {tree(depth-1)})'

    for route in routes:
        block = ROUTES[route].replace('K', str(rng.randrange(2, 12)))
        effect = f'x = (x + {tree(rng.randrange(1, 4))}) & 65535'
        blocks.append(f'do\n{block}\n{effect}\nend')
    return '', '\n'.join(blocks)


# Lua manual §9. Repetition counts one witness for each of zero and nonzero
# occurrences. A nonempty list thus needs both singleton and longer examples.
LEVELS = ('or', 'and', '< > <= >= ~= ==', '|', '~', '&', '<< >>',
          '..', '+ -', '* / // %', '', '^')
BINARY = {op: rank for rank, group in enumerate(LEVELS, 1) for op in group.split()}
SYNTAX = {
    'chunk': 'block',
    'block': 'statements no-statements return no-return',
    'stat': '; assign call label break goto do while repeat if numeric-for generic-for function local-function local',
    'if': 'elseif no-elseif else no-else',
    'numeric-for': 'step default',
    'local': 'initialized uninitialized',
    'attnamelist': 'one many',
    'attrib': 'none const close',
    'retstat': 'empty values semicolon no-semicolon',
    'label': '::Name::',
    'funcname': 'simple dotted method ordinary',
    'varlist': 'one many',
    'var': 'name index field',
    'namelist': 'one many',
    'explist': 'one many',
    'exp': 'nil false true number string ... functiondef prefixexp tableconstructor binary unary',
    'prefixexp': 'var call group',
    'functioncall': 'ordinary method',
    'args': 'empty explist table string',
    'functiondef': 'anonymous',
    'funcbody': 'parameters empty',
    'parlist': 'named mixed variadic',
    'tableconstructor': 'empty fields',
    'fieldlist': 'one many trailing no-trailing',
    'field': 'key name value',
    'fieldsep': ', ;',
    'binop': ' '.join(BINARY),
    'unop': '- not # ~',
}
LEXICAL = {
    'Name': 'identifier',
    'Numeral': 'decimal hex decimal-fraction hex-fraction decimal-exponent binary-exponent',
    'LiteralString': 'single double long',
    'escape': 'simple decimal hex unicode whitespace',
    'comment': 'short long',
}
SYNTAX_KEYS = {f'{k}/{v}' for k, opts in SYNTAX.items() for v in opts.split()}
LEXICAL_KEYS = {f'{k}/{v}' for k, opts in LEXICAL.items() for v in opts.split()}
KEYWORDS = set('and break do else elseif end false for function goto if in local nil not or repeat return then true until while'.split())
TOKEN = re.compile(
    r'(?P<space>\s+)|(?P<long>(?:--)?\[(?P<level>=*)\[.*?\](?P=level)\])'
    r'|(?P<comment>--[^\n\r]*)|(?P<short>"(?:\\.|[^"\\])*"|\'(?:\\.|[^\'\\])*\')'
    r'|(?P<number>0[xX](?:[\da-fA-F]+\.?[\da-fA-F]*|\.[\da-fA-F]+)(?:[pP][+-]?\d+)?'
    r'|(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)'
    r'|(?P<word>[a-zA-Z_][a-zA-Z_0-9]*)|(?P<op>\.\.\.|\.\.|::|//|<<|>>|[<>=~]=|.)', re.S)


def tokens(source, hits):
    """Quoted code or comments cannot count as statements or operators."""
    for match in TOKEN.finditer(source):
        kind, text = match.lastgroup, match.group()
        if kind == 'space':
            continue
        if kind == 'comment' or kind == 'long' and text.startswith('--'):
            hits.add('comment/short' if kind == 'comment' else 'comment/long')
        elif kind == 'word' and text not in KEYWORDS:
            hits.add('Name/identifier')
            yield text if text in ('const', 'close') else 'Name'
        elif kind == 'number':
            num = text.lower()
            base = 'hex' if num.startswith('0x') else 'decimal'
            hits.add('Numeral/' + base)
            if '.' in num:
                hits.add(f'Numeral/{base}-fraction')
            if ('p' if base == 'hex' else 'e') in num:
                hits.add('Numeral/binary-exponent' if base == 'hex' else 'Numeral/decimal-exponent')
            yield 'number'
        elif kind in ('long', 'short'):
            hits.add('LiteralString/' + ('long' if kind == 'long' else 'single' if text[0] == "'" else 'double'))
            if kind == 'short':
                for esc in re.findall(r'\\(.)', text, re.S):
                    form = 'decimal' if esc.isdigit() else {'x': 'hex', 'u': 'unicode', 'z': 'whitespace'}.get(esc, 'simple')
                    hits.add('escape/' + form)
            yield 'string'
        else:
            yield text




class Census:
    """Parse generated chunks separately from the generator. PUC checks semantics."""
    def __init__(self, source):
        self.hits = set()
        self.words = [*tokens(source, self.hits), 'EOF']
        self.i = 0
        self.block()
        self.take('EOF')
        self.hit('chunk', 'block')

    @property
    def word(self):
        return self.words[self.i]

    def hit(self, rule, option):
        self.hits.add(f'{rule}/{option}')

    def accept(self, word):
        if self.word == word or word == 'Name' and self.word in ('const', 'close'):
            self.i += 1
            return True
        return False

    def take(self, word):
        if not self.accept(word):
            raise ValueError(f'expected {word} at token {self.i} near {self.words[self.i:self.i+6]}')

    def sequence(self, rule, parse):
        parse()
        self.hit(rule, 'many' if self.word == ',' else 'one')
        while self.accept(','):
            parse()

    def expressions(self):
        self.sequence('explist', self.expression)

    def block(self):
        stop = ('end', 'until', 'else', 'elseif', 'EOF')
        start = self.i
        while self.word not in (*stop, 'return'):
            self.hit('stat', self.statement())
        self.hit('block', 'no-statements' if self.i == start else 'statements')
        if not self.accept('return'):
            self.hit('block', 'no-return')
            return
        self.hit('block', 'return')
        if self.word in (*stop, ';'):
            self.hit('retstat', 'empty')
        else:
            self.hit('retstat', 'values')
            self.expressions()
        self.hit('retstat', 'semicolon' if self.accept(';') else 'no-semicolon')

    def local_name(self):
        self.take('Name')
        if self.accept('<'):
            if self.word not in ('const', 'close'):
                raise ValueError('unsupported local attribute')
            self.hit('attrib', self.word)
            self.i += 1
            self.take('>')
        else:
            self.hit('attrib', 'none')

    def statement(self):
        op = self.word
        if op in (';', 'break'):
            self.i += 1
        elif self.accept('::'):
            self.take('Name')
            self.take('::')
            self.hit('label', '::Name::')
            return 'label'
        elif self.accept('goto'):
            self.take('Name')
        elif self.accept('local'):
            if self.accept('function'):
                self.take('Name')
                self.function()
                return 'local-function'
            self.sequence('attnamelist', self.local_name)
            if self.accept('='):
                self.hit('local', 'initialized')
                self.expressions()
            else:
                self.hit('local', 'uninitialized')
        elif self.accept('function'):
            self.take('Name')
            self.hit('funcname', 'dotted' if self.word == '.' else 'simple')
            while self.accept('.'):
                self.take('Name')
            if self.accept(':'):
                self.hit('funcname', 'method')
                self.take('Name')
            else:
                self.hit('funcname', 'ordinary')
            self.function()
        elif self.accept('repeat'):
            self.block()
            self.take('until')
            self.expression()
        elif self.accept('if'):
            self.expression()
            self.take('then')
            self.block()
            self.hit('if', 'elseif' if self.word == 'elseif' else 'no-elseif')
            while self.accept('elseif'):
                self.expression()
                self.take('then')
                self.block()
            self.hit('if', 'else' if self.word == 'else' else 'no-else')
            if self.accept('else'):
                self.block()
            self.take('end')
        elif op in ('do', 'while', 'for'):
            if self.accept('while'):
                self.expression()
            elif self.accept('for'):
                if self.words[self.i+1] == '=':
                    op = 'numeric-for'
                    self.take('Name')
                    self.take('=')
                    self.expression()
                    self.take(',')
                    self.expression()
                    self.hit(op, 'step' if self.word == ',' else 'default')
                    if self.accept(','):
                        self.expression()
                else:
                    op = 'generic-for'
                    self.sequence('namelist', lambda: self.take('Name'))
                    self.take('in')
                    self.expressions()
            self.take('do')
            self.block()
            self.take('end')
        else:
            first = self.prefix()
            if first == 'call':
                return 'call'
            if first != 'var':
                raise ValueError('expected assignment or call')
            self.hit('varlist', 'many' if self.word == ',' else 'one')
            while self.accept(','):
                if self.prefix() != 'var':
                    raise ValueError('expected assignment variable')
            self.take('=')
            self.expressions()
            return 'assign'
        return op

    def expression(self, minimum=1):
        kind = self.word
        if kind in ('nil', 'false', 'true', 'number', 'string', '...'):
            self.i += 1
        elif self.accept('function'):
            kind = 'functiondef'
            self.hit(kind, 'anonymous')
            self.function()
        elif kind == '{':
            kind = 'tableconstructor'
            self.table()
        elif kind in ('-', 'not', '#', '~'):
            self.hit('unop', kind)
            kind = 'unary'
            self.i += 1
            self.expression(11)
        else:
            kind = 'prefixexp'
            self.hit('prefixexp', self.prefix())
        self.hit('exp', kind)
        while BINARY.get(self.word, 0) >= minimum:
            op = self.word
            self.i += 1
            self.hit('exp', 'binary')
            self.hit('binop', op)
            self.expression(BINARY[op] + (op not in ('..', '^')))

    def prefix(self):
        if self.accept('('):
            self.expression()
            self.take(')')
            kind = 'group'
        else:
            self.take('Name')
            self.hit('var', 'name')
            kind = 'var'
        while self.word in ('[', '.', '(', '{', 'string', ':'):
            self.hit('prefixexp', kind)
            if self.accept('['):
                self.expression()
                self.take(']')
                self.hit('var', 'index')
                kind = 'var'
            elif self.accept('.'):
                self.take('Name')
                self.hit('var', 'field')
                kind = 'var'
            elif self.word in ('(', '{', 'string', ':'):
                kind = 'call'
                if self.accept(':'):
                    self.take('Name')
                    self.hit('functioncall', 'method')
                else:
                    self.hit('functioncall', 'ordinary')
                if self.accept('('):
                    self.hit('args', 'empty' if self.word == ')' else 'explist')
                    if self.word != ')':
                        self.expressions()
                    self.take(')')
                elif self.word == '{':
                    self.hit('args', 'table')
                    self.table()
                else:
                    self.take('string')
                    self.hit('args', 'string')
        return kind

    def function(self):
        self.take('(')
        self.hit('funcbody', 'empty' if self.word == ')' else 'parameters')
        if self.accept('...'):
            self.hit('parlist', 'variadic')
        elif self.word != ')':
            count = 1
            self.take('Name')
            while self.word == ',' and self.words[self.i+1] != '...':
                self.i += 1
                self.take('Name')
                count += 1
            self.hit('namelist', 'one' if count == 1 else 'many')
            if self.accept(','):
                self.take('...')
                self.hit('parlist', 'mixed')
            else:
                self.hit('parlist', 'named')
        self.take(')')
        self.block()
        self.take('end')

    def table(self):
        self.take('{')
        if self.accept('}'):
            self.hit('tableconstructor', 'empty')
            return
        self.hit('tableconstructor', 'fields')
        count = 0
        while True:
            count += 1
            if self.accept('['):
                self.expression()
                self.take(']')
                self.take('=')
                self.hit('field', 'key')
            elif self.words[self.i+1] == '=':
                self.take('Name')
                self.take('=')
                self.hit('field', 'name')
            else:
                self.hit('field', 'value')
            self.expression()
            if self.word not in (';', ','):
                self.hit('fieldlist', 'no-trailing')
                break
            self.hit('fieldsep', self.word)
            self.i += 1
            if self.word == '}':
                self.hit('fieldlist', 'trailing')
                break
        self.hit('fieldlist', 'many' if count > 1 else 'one')
        self.take('}')


def coverage(source):
    hits = Census(source).hits
    return dict(syntax=sorted(hits & SYNTAX_KEYS), lexical=sorted(hits & LEXICAL_KEYS))


def ledger(cases):
    """Give every alternative an independently checkable list of witnesses."""
    result = {}
    for label, required in (('syntax', SYNTAX_KEYS), ('lexical', LEXICAL_KEYS)):
        witnesses = {key: [c['seed'] for c in cases if key in c['grammar'][label]]
                     for key in sorted(required)}
        missing = [key for key, seeds in witnesses.items() if not seeds]
        result[label] = dict(total=len(required), covered=len(required)-len(missing),
                             missing=missing, witnesses=witnesses)
    return result


def main():
    import argparse
    import hashlib
    import json
    from pathlib import Path
    import subprocess
    import lua_programs

    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--seed', type=int, default=0)
    parser.add_argument('--matrices', type=int, default=1)
    parser.add_argument('--lua', default='lua5.4')
    parser.add_argument('--out', type=Path, required=True, help='new directory for Lua sources and grammar.json')
    args = parser.parse_args()
    if args.matrices < 1:
        parser.error('--matrices must be positive')
    version = subprocess.check_output([args.lua, '-v'], timeout=5, stderr=subprocess.STDOUT).decode().strip()
    if not version.startswith('Lua 5.4.'):
        parser.error('use PUC Lua 5.4 with --lua')
    args.out.mkdir(parents=True, exist_ok=False)
    cases = []
    for seed in range(args.seed, args.seed + args.matrices * len(lua_programs.LEVELS)**2):
        spec = lua_programs.coverage(seed, 'apps', generator='v2')
        path = args.out / f'{seed}.lua'
        path.write_text(lua_programs.program(seed, 'apps', generator='v2'))
        outputs = {}
        for n in ('0', '-1', '1'):
            output = subprocess.check_output([args.lua, path, n], timeout=10)
            outputs[n] = int(output)
        data = path.read_bytes()
        cases.append(dict(seed=seed, source=path.name, size=spec['size'], complexity=spec['complexity'],
                          pressure=spec['pressure'], sha256=hashlib.sha256(data).hexdigest(),
                          outputs=outputs, grammar=coverage(data.decode())))
    summary = ledger(cases)
    report = dict(generator='v2', oracle=version, cases=cases, **summary)
    path = args.out / 'grammar.json'
    path.write_text(json.dumps(report, indent=2) + '\n')
    print(f'{path} — {len(cases)} programs checked by {version}')
    for label, entry in summary.items():
        print(f"{label} {entry['covered']}/{entry['total']} missing {entry['missing']}")
    return int(any(entry['missing'] for entry in summary.values()))


if __name__ == '__main__':
    raise SystemExit(main())
