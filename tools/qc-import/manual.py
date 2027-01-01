"""Audit declared manual producers against their actual allocation and stores."""
from collections import Counter
import os
from pathlib import Path
from subprocess import check_output
import sys
from tempfile import TemporaryDirectory

from lower import Unsupported, read
from layouts import Tracking, check, field_class, natural, overlay, verify


def made():
    with TemporaryDirectory() as work:
        overlay(work)
        surface = Path(work) / 'qc/kernel/surface.qc'
        text = surface.read_text()
        check(text.count('  expand)') == 1, 'unexpected expander entry')
        query = Path(__file__).with_suffix('.qc').read_text()
        surface.write_text(text.replace('  expand)', query + ')'))
        result = check_output([Path('target/release/qx').absolute()], cwd=work,
                              env={**os.environ, 'EXPAND': 'js', 'ENTRY': '0'}, timeout=20)
    return read(result.decode())


def fields(meta):
    _, name, form, [tag, _, headlen, _], rows = meta
    check(form == 'made' and tag == '-1' and headlen == '0', 'unsupported header')
    result = ''
    for i, (slot, rest, ks) in enumerate(rows):
        check(natural(slot) == i and (rest == '0' or (rest == '1' and i + 1 == len(rows))), 'invalid field')
        if rest == '1':
            result += '*'
        result += field_class(ks)
    return result


def slot(x, defs):
    if isinstance(x, str) and not x.isdigit():
        x = defs[x]
    return natural(x)


def stores(body):
    while isinstance(body, list) and body[0] == 'let':
        for _, value in body[1]:
            yield value
        body = body[2]
    yield body


def fixed(b, body, defs, n, extra=0):
    seen = set()
    lines = list(stores(body))
    for v in lines[:-1]:
        match v:
            case ['%store', var, pos, _] if var == b:
                j = slot(pos, defs)
                check(j < n and j not in seen, 'unexpected or duplicate write')
                seen.add(j)
            case ['inside-put', var, pos, _] if var == b and extra > 0:
                j = n + natural(pos)
                check(j < n + extra and j not in seen, 'bad inline write')
                seen.add(j)
            case _:
                raise Unsupported('external initialization')
    check(seen == set(range(n + extra)), 'incomplete header')
    return lines[-1]


def prove(owner, desc, alloc, var, body, defs):
    ty, mask, names, init = desc
    prefix, _, tail = mask.partition('*')
    n = len(prefix)
    size = alloc[1]
    if ty == 'WeakBody' or any(isinstance(v, list) and v[0] == 'heap-weak!' for v in stores(body)):
        return 'weak'
    if not n and tail:
        if size == '0':
            return 'empty'
        if len(defs[owner]) == 3 and alloc is defs[owner][2] and isinstance(size, str) and size.endswith('%int'):
            return 'vector'
        return 'unresolved'
    if var is None:
        return 'unresolved'
    if ty == 'JSObject':
        check(n == slot('O-WORDS', defs) and slot('T-SHAPE', defs) == names.index('shape')
              and slot('T-SLOTS', defs) == names.index('slots'), 'object layout')
        match size:
            case 'O-WORDS':
                count = 0
            case ['%add', 'O-WORDS', count]:
                count = 0 if count.endswith('%int') else natural(count)
            case _:
                raise Unsupported('wrong object size')
        writes = list(stores(body))
        if writes[0][0] == init:
            check(writes[0][1] == var and len(writes) == 3
                  and writes[1][:3] == ['%store', var, str(names.index('data'))]
                  and writes[2] == var and size == 'O-WORDS', 'delegated head')
            _, args, head = defs[init]
            check(fixed(args[0], head, defs, n) == '0', 'wrong shared initializer')
        else:
            end = fixed(var, body, defs, n, count)
            check(end == (['heap-inner!', var, 'T-SLOTS'] if isinstance(size, list) else var), 'self edge mismatch')
            if count:
                _, [o, i, v], direct = defs['inside-put']
                check(direct == ['%store', o, ['%add', 'O-WORDS', i], v], 'wrong inline base')
        return 'object'
    if ty == 'Env':
        check([slot(k, defs) for k in ('F-UP', 'F-TOP', 'F-SLOTS')] ==
              [names.index(f) for f in ('outer', 'top', 'vars')], 'frame offsets')
        check(size == str(n) or isinstance(size, list) and len(size) == 3 and size[:2] == ['%add', str(n)]
              and size[2].endswith('%int'), 'wrong env prefix')
        check(fixed(var, body, defs, n) == var, 'frame must return initialized env')
        return 'env'
    if tail:
        return 'unresolved'
    check(slot(size, defs) == n, 'wrong width')
    check(fixed(var, body, defs, n) == var, 'unrecognized return')
    return 'record'


class Manual(Tracking):
    def __init__(self, *args):
        super().__init__(*args)
        self.made = {}
        self.bindings = {}
        self.marked = []
        for owners, t, meta, names, init in made():
            for owner in owners:
                check(owner not in self.made, 'ambiguous producer')
                self.made[owner] = (t, fields(meta), names, init)

    def expr(self, x, env):
        match x:
            case ['let', bindings, body]:
                for var, a in bindings:
                    if isinstance(a, list) and a and a[0] == '%alloc':
                        self.bindings[id(a)] = (var, body)
            case ['%alloc', _]:
                owner = self.active[-1]
                v, body = self.bindings.get(id(x), (None, None))
                if owner in self.made:
                    site = prove(owner, self.made[owner], x, v, body, self.defs)
                    self.marked.append((site, owner, *self.made[owner][:2]))
        return super().expr(x, env)


def controls():
    header = [['0', '0', ['int']], ['1', '0', ['ptr']], ['2', '1', ['int', 'ptr']]]
    check(fields(['=X', 'X', 'made', ['-1', [], '0', []], header]) == 'NR*U', 'kind mismatch')
    body = ['let', [['_', ['%store', 'e', '0', 'a']], ['_', ['%store', 'e', '1', 'b']]], 'e']
    args = ('env', ('Env', 'RR*U', ['outer', 'top', 'vars'], []), ['%alloc', '2'], 'e', body)
    facts = {'F-UP': '0', 'F-TOP': '1', 'F-SLOTS': '2'}
    check(prove(*args, facts) == 'env', 'valid header rejected')
    for case in [
            lambda: prove(*args, {**facts, 'F-TOP': '2'}),
            lambda: prove(*args[:2], ['%alloc', '1'], *args[3:], facts),
            lambda: fixed('e', body, facts, 1),
            lambda: fixed('e', body, facts, 3),
            lambda: fixed('other', body, facts, 2),
            lambda: fields(['=X', 'X', 'made', ['-1', [], '0', []], header + header])]:
        try:
            case()
        except Unsupported:
            continue
        raise Unsupported('accepted invalid manual layout')


if __name__ == '__main__':
    controls()
    p = verify(*sys.argv[2:], constructor=Manual)
    print('Manual sites with a producer declaration:', len(p.marked), Counter(r[0] for r in p.marked))
    for row in sorted(p.marked):
        print(*row)
    print('No declaration:', ' '.join(sorted(set(p.raw) - set(p.made))))
