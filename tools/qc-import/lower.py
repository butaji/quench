"""Lower a closed fragment of expanded experimental QC to minimal QC."""
import itertools
import re
import struct
import sys
from typing import NamedTuple
from pathlib import Path

TOKEN = re.compile(r'\s+|;[^\n]*|"(?:\\.|[^"\\])*"|[()]|[^\s();"]+')
NUMBER = re.compile(r'-?[0-9]+')
OPS = dict(zip(
    '%add %sub %mul %div %rem %lt %le %eq %eq? %and %or %xor %shl %shr'.split(),
    '+ - * / % < <= = rt-equal & | ^ << >>>'.split(), strict=True))


class Unsupported(ValueError):
    pass


def read(text):
    """Read one S-expression printed by the upstream expander."""
    stack = [[]]
    at = 0
    while at < len(text):
        token = TOKEN.match(text, at)
        if not token:
            raise Unsupported(f'unknown token at {at}')
        at = token.end()
        t = token[0]
        if t.isspace() or t.startswith(';'):
            continue
        if t == '(':
            stack.append([])
        elif t == ')':
            if len(stack) == 1:
                raise Unsupported('unexpected closing parenthesis')
            item = stack.pop()
            stack[-1].append(item)
        else:
            stack[-1].append(t)
    if len(stack) != 1 or len(stack[0]) != 1:
        raise Unsupported('expected one complete expanded form')
    return stack[0][0]


def q(*args):
    return '(' + ' '.join(map(str, args)) + ')'


def is_fn(x):
    return isinstance(x, list) and len(x) == 3 and x[0] == 'fn'


def unpack(form):
    if len(form) != 3 or form[0] != 'let':
        raise Unsupported('expected (let ((name value) ...) entry)')
    _, bindings, entry = form
    names = []
    while isinstance(entry, list) and entry and entry[0] == '%cons':
        _, n, entry = entry
        names.append(n)
    if entry != ['quote', []]:
        names.append(entry)
    if not all(isinstance(n, str) for n in names):
        raise Unsupported('expected a root name or a list of root names')
    return bindings, names


class Fn(NamedTuple):
    name: str
    captures: tuple = ()


FLOAT_OPS = {'%fadd': 'f+', '%fsub': 'f-', '%fmul': 'f*', '%fdiv': 'f/',
             '%flt': 'f<', '%feq': 'f=', '%ffloor': 'floor', '%f2i': 'trunc'}
RUNTIME = set('alloc load store car cdr symbytes symcat symbyte byte-len addr slice hash kind sym2f len find sys-text byte-set bytes-new sys-out f2sym word state poke'.split())


class Lower:
    specialize = True
    direct, indirect = 'def', 'closed'

    def __init__(self, definitions):
        self.counter = itertools.count()
        self.defs = dict(definitions)
        self.out = {}
        self.active = []
        self.used = set()
        self.setup = []
        self.local = {}
        self.tables = {}
        self.globals = []

    def global_room(self, room, code):
        self.globals.append(room)
        self.setup.append(q('store8', room, 0, code))
        return q('room', room, 8)

    def tmp(self):
        return 'v' + str(next(self.counter))

    def use(self, n, fixed=()):
        """Specialize known function arguments and pass captures as extra parameters."""
        if n not in self.defs:
            raise Unsupported(f'unmapped symbol {n}')
        key = 'x-' + n + ''.join(f'-at-{i}-{f.name}' for i, f in fixed)
        if key in self.out:
            return key
        self.active.append(n)
        self.used.add(n)
        self.out[key] = None
        value = self.defs[n]
        if is_fn(value):
            _, params, body = value
            env = {p: self.tmp() for p in params}
            for i, f in fixed:
                env[params[i]] = Fn(f.name, tuple(self.tmp() for _ in f.captures))
            formal = [v for v in env.values() if isinstance(v, str)]
            for i, _ in fixed:
                formal.extend(env[params[i]].captures)
            if n in self.local:
                self_name, captures = self.local[n]
                caller = []
                for v, f in captures.items():
                    if isinstance(f, Fn):
                        env[v] = Fn(f.name, tuple(self.tmp() for _ in f.captures))
                        caller.extend(env[v].captures)
                    else:
                        env[v] = self.tmp()
                        caller.append(env[v])
                formal.extend(caller)
                if self_name:
                    env[self_name] = Fn(n, tuple(caller))
            code = self.expr(body, env)
            self.out[key] = self.definition(self.direct, key, formal, code)
        elif isinstance(value, str) and NUMBER.fullmatch(value):
            self.out[key] = q(self.direct, q(key), value)
        else:
            # Keep identity, including for structured constants like PUNCT.
            room = key + '-value'
            code = self.expr(value, {})
            self.out[key] = self.global_room(room, code) + '\n' + q(self.direct, q(key), q('load8', room, 0))
        self.active.pop()
        return key

    @staticmethod
    def mentions(v, form):
        if isinstance(form, str):
            return v == form
        return bool(form) and form[0] != 'quote' and any(Lower.mentions(v, item) for item in form)

    def protected(self, form, env):
        """Catch an abortive transfer with the body enclosed in a unary QC call."""
        name = 'x-guard-' + self.tmp()
        scope, pairs = {}, []
        captures = [v for v in env if self.mentions(v, form)]
        actual = 'RT-NIL'
        for v in reversed(captures):
            if isinstance(env[v], Fn):
                raise Unsupported('function captured by reset')
            actual = q('rt-pair', env[v], actual)
        arg = spine = self.tmp()
        for v in captures:
            scope[v] = self.tmp()
            tail = self.tmp()
            pairs.extend((scope[v], q('rt-car', spine), tail, q('rt-cdr', spine)))
            spine = tail
        code = self.expr(form, scope)
        if pairs:
            code = q('let', q(*pairs), code)
        self.out[name] = q(self.indirect, q(name, arg), code)
        return self.guard(name, actual)

    def guard(self, name, actual):
        return q('int', q('catch', name, actual))

    def function(self, x, env, self_name=None):
        if isinstance(x, str):
            if x in env:
                return env[x] if isinstance(env[x], Fn) else None
            if is_fn(self.defs.get(x)):
                return Fn(x)
        if is_fn(x):
            name = 'lambda-' + self.tmp()
            _, params, body = x
            captures = [v for v in env if v not in params and v != self_name and self.mentions(v, body)]
            self.defs[name] = x
            self.local[name] = (self_name, {v: env[v] for v in captures})
            args = []
            for v in captures:
                if isinstance(env[v], Fn):
                    args.extend(env[v].captures)
                else:
                    args.append(env[v])
            return Fn(name, tuple(args))
        return None

    def quote(self, data):
        if isinstance(data, list):
            # Long Unicode ranges become native QC data, avoiding a call per element.
            if len(data) >= 32 and all(isinstance(v, str) and v.isdigit()
                                       and int(v) < 2**32 for v in data):
                key = tuple(data)
                if key not in self.tables:
                    if len(data) >= 4096:
                        raise Unsupported('literal exceeds 16-bit QC term size')
                    self.out['x-tables'] = '(use "js/import/literals.qc")'
                    table = 'x-data-' + self.tmp()
                    terms = [part for v in data for part in (int(v) & 65535, int(v) >> 16)]
                    fill = table + '-fill'
                    room = table + '-room'
                    self.out[table] = '\n'.join([
                        q('data', q(table), *terms),
                        q('def', q(fill, 'to'), q('term-words', 'to', q(table), len(terms))),
                        q('room', room, 4 * len(data), fill)])
                    self.tables[key] = q('x-list-from-words', room, len(data))
                return self.tables[key]
            z = 'RT-NIL'
            # kernel.rs writes an actual dot symbol as ".". A bare dot
            # introduces the non-list tail of a pair, even after many heads.
            if len(data) >= 3 and data[-2] == '.':
                z = self.quote(data[-1])
                data = data[:-2]
            for item in reversed(data):
                z = q('rt-pair', self.quote(item), z)
            return z
        if data in ('#true', '#false'):
            return 'RT-TRUE' if data == '#true' else 'RT-FALSE'
        if NUMBER.fullmatch(data):
            return data
        if not data.startswith('"'):
            data = '"' + data.replace('\\', '\\\\').replace('"', '\\"') + '"'
        return q('rt-sym', data)

    def definition(self, how, key, formal, code):
        # Minimal QC has eight argument registers. Pack excess values
        # into an immutable pair spine so they survive tail calls.
        if len(formal) > 8:
            tail = self.tmp()
            spine = tail
            unpack = []
            for v in formal[7:-1]:
                next_tail = self.tmp()
                unpack.extend((v, q('rt-car', spine), next_tail, q('rt-cdr', spine)))
                spine = next_tail
            unpack.extend((formal[-1], spine))
            code = q('let', q(*unpack), code)
            formal = [*formal[:7], tail]
        return q(how, q(key, *formal), code)

    def closure(self, f, slot=None, patches=None):
        """Bridge a lifted function into minimal's numbered function table."""
        direct = self.use(f.name)
        entry = direct + '-entry'
        n = len(self.defs[f.name][1])
        if entry not in self.out:
            captures = []
            for i in range(len(f.captures)):
                captures.append(q('rt-capture', 'me', i))
            args = [self.tmp() for _ in range(n)]
            body = self.apply(direct, [*args, *captures])
            self.out[entry] = self.definition(self.indirect, entry, ['me', *args], body)
        v = slot or self.tmp()
        alloc = q('rt-closure', entry, n, len(f.captures))
        stores = [q('rt-save', v, i, c) for i, c in enumerate(f.captures)]
        if slot:
            patches.extend(stores)
            return alloc
        if f.name in self.local:
            return q('let', q(v, alloc), *stores, v)
        if entry + '-global' not in self.out:
            self.out[entry + '-global'] = self.global_room(entry + '-global', alloc)
        return q('load8', entry + '-global', 0)

    @staticmethod
    def apply(name, actual):
        while len(actual) > 8:
            actual[-2:] = [q('rt-pair', *actual[-2:])]
        return q(name, *actual)

    def expr(self, x, env):
        if isinstance(x, str):
            if x in env:
                if isinstance(env[x], Fn):
                    return self.closure(env[x])
                return env[x]
            if NUMBER.fullmatch(x):
                return x
            if re.fullmatch(r'-?[0-9]+(?:\.[0-9]+)?(?:[eE][+-]?[0-9]+)?', x):
                bits = struct.unpack('<Q', struct.pack('<d', float(x)))[0]
                return q('rt-float', hex(bits))
            if x in ('#true', '#false'):
                return self.quote(x)
            if x == 'STR-BYTES' and x not in self.defs:
                return 3
            if is_fn(self.defs.get(x)):
                return self.closure(Fn(x))
            return q(self.use(x))

        if not x:
            return 'RT-NIL'
        h, *a = x
        def e(v):
            return self.expr(v, env)

        if not isinstance(h, str) or isinstance(env.get(h), str) or (h not in env and h in self.defs and not is_fn(self.defs[h])):
            v = self.tmp()
            return q('let', q(v, e(h)), q('int', self.apply('call ' + q('rt-entry', v, len(a)), [v, *map(e, a)])))
        if h == 'fn':
            return self.closure(self.function(x, env))

        if h == 'let':
            scope = env.copy()
            pairs = []
            if len(a[0]) > 1 and any(is_fn(form) for _, form in a[0]):
                patches = []
                # As in the seed, fill recursive captures after all bindings exist.
                scope.update({k: self.tmp() for k, _ in a[0]})
                for k, form in a[0]:
                    code = self.closure(self.function(form, scope), scope[k], patches) if is_fn(form) else self.expr(form, scope)
                    pairs.extend([scope[k], code])
                return q('let', q(*pairs), *patches, self.expr(a[1], scope))
            for v, form in a[0]:
                f = self.function(form, scope, v)
                if f:
                    scope[v] = f
                else:
                    k = self.tmp()
                    pairs.extend([k, self.expr(form, scope)])
                    scope[v] = k
            body = self.expr(a[1], scope)
            return q('let', q(*pairs), body) if pairs else body
        if h == 'if':
            return q('if', q('rt-truth?', e(a[0])), e(a[1]), e(a[2]))
        # Native print-ops compares boxed words here. Converting both to
        # pointers would collapse every integer key and the empty dict slot.
        match x:
            case ['%eq', ['%addr', left], ['%addr', right]]:
                return q('=', e(left), e(right))
            case ['%eq?', ['%kind', v], ['quote', str(tag)]] | ['%eq?', ['quote', str(tag)], ['%kind', v]] if tag.isalpha():
                return q('rt-kind-is', e(v), '"' + tag + '"')
        if h in OPS:
            return q(OPS[h], *map(e, a))
        if h in ('%said-bool', '%said-int'):
            return e(a[0])
        if h == '%read' and a[0] in ('1', '2', '4', '8'):
            return q('rt-read', a[0], q('int', e(a[1])))
        if h.startswith('%') and h[1:] in RUNTIME:
            return q('rt-' + h[1:], *map(e, a))
        if h == '%fbits':
            return q('rt-bits', e(a[0]))
        if h == '%i2f':
            return q('rt-float', q('int', q('float', e(a[0]))))
        if h in FLOAT_OPS:
            op = FLOAT_OPS[h]
            result = q(op, *(q('num', q('rt-bits', e(v))) for v in a))
            if op in ('trunc', 'f<', 'f='):
                return result
            return q('rt-float', q('int', result))
        if h == 'quote':
            return self.quote(a[0])
        if h == '%null?':
            return q('=', e(a[0]), 'RT-NIL')
        if h == '%cons':
            return q('rt-pair', *map(e, a))
        if h == 'reset':
            return self.protected(a[0], env)
        if h == 'shift':
            if len(a) != 2 or not isinstance(a[0], str) or self.mentions(a[0], a[1]):
                raise Unsupported('resumable continuation')
            return q('do', q('throw', e(a[1])), 0)
        target = self.function(h, env)
        if not target:
            raise Unsupported(f'unmapped operator {h}')
        if len(a) != len(self.defs[target.name][1]):
            raise Unsupported(f'wrong arity for {target.name}')
        fixed, actual = [], []
        for i, arg in enumerate(a):
            f = self.function(arg, env) if self.specialize else None
            if f:
                fixed.append((i, f))
            else:
                actual.append(e(arg))
        for _, f in fixed:
            actual.extend(f.captures)
        actual.extend(target.captures)
        return self.apply(self.use(target.name, fixed), actual)


def main(inputs):
    definitions = {}
    roots = []
    for path in inputs:
        bindings, names = unpack(read(Path(path).read_text()))
        roots.extend(names)
        for key, value in bindings:
            if key in definitions and definitions[key] != value:
                raise Unsupported(f'conflicting definitions of {key}')
            definitions[key] = value
    if not roots:
        raise Unsupported('expected at least one root')
    lower = Lower(definitions)
    try:
        for n in roots:
            lower.use(n)
    except Unsupported as ex:
        raise Unsupported(' -> '.join(lower.active + [str(ex)])) from ex
    lower.out['x-init'] = q('def', q('x-init'), *lower.setup, 0)
    source = '\n'.join(lower.out.values()) + '\n'
    sys.stdout.buffer.write(source.encode('utf-8', 'surrogateescape'))
    print(f'{len(roots)} roots, {len(lower.used.intersection(definitions))} reachable upstream definitions, '
          f'{len(lower.out)} emitted, {len(definitions)} expanded bindings', file=sys.stderr)


if __name__ == '__main__':
    try:
        main(sys.argv[1:])
    except Unsupported as ex:
        sys.exit(str(ex))
