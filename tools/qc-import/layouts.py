"""Carry Surface's record declarations through expansion in a disposable overlay."""
from collections import Counter
from contextlib import redirect_stdout
from hashlib import sha256
from io import StringIO
from pathlib import Path
import os
import re
from subprocess import check_output
from tempfile import TemporaryDirectory
import sys

from lower import Unsupported, q, read
import runtime


def check(ok, message):
    if not ok:
        raise Unsupported(message)


def overlay(directory):
    # The expansion rule is private to this temporary source tree. Its
    # original name is quoted so alpha-renaming cannot erase provenance.
    root = Path(directory)
    (root / 'qc/kernel').mkdir(parents=True)
    surface = Path('qc/kernel/surface.qc')
    for parent in ('qc', 'qc/kernel'):
        for p in Path(parent).iterdir():
            if p not in (surface.parent, surface):
                (root / p).symlink_to(p.absolute())
    source = surface.read_text()
    anchor = '      (made-sized\n'
    alloc = '(l2 (quote %alloc) size)'
    check(source.count(anchor) == source.count(alloc) == 1, 'Surface allocation rule changed')
    helper = Path(__file__).with_name('record.qc').read_text()
    source = source.replace(anchor, helper + anchor)
    (root / surface).write_text(source.replace(
        alloc, '(l3 (quote %record) size (l2 (quote quote) (record-layout bx c)))'))


def surface_query(query, group="js", entry="0"):
    with TemporaryDirectory() as work:
        overlay(work)
        surface = Path(work) / 'qc/kernel/surface.qc'
        text = surface.read_text()
        check(text.count('  expand)') == 1, 'unexpected expander entry')
        surface.write_text(text.replace('  expand)', query + ')'))
        result = check_output([Path('target/release/qx').absolute()], cwd=work,
                              env={**os.environ, 'EXPAND': group, 'ENTRY': entry}, timeout=20)
    return read(result.decode())


def natural(x):
    check(isinstance(x, str) and re.fullmatch('0|[1-9][0-9]*', x), 'invalid index or size')
    return int(x)


def field_class(kinds):
    """Raw scalar, candidate reference, or integer/reference union."""
    raw = {'int', '"nil"', 'bool'}
    refs = set(kinds) - raw
    check(kinds and refs <= {'sym', 'fn', 'ptr', 'list', 'float'}, 'unknown field kind')
    return 'N' if not refs else 'U' if 'int' in kinds else 'R'


def layout(var, alloc, body):
    match alloc:
        case ['%record', size, ['quote', [name, owner, form, [tag, heads, headlen, init], fields]]]:
            pass
        case _:
            raise Unsupported('expected fixed record descriptor')
    n, prefix = natural(size), natural(headlen)
    check(isinstance(name, str) and isinstance(owner, str) and owner and
          form in ('class', 'block', 'state'), 'unknown allocation form')
    check(var == name or re.fullmatch(re.escape(name) + r'%b[0-9]+', var), 'binding mismatch')
    check((prefix > 0) == (form == 'class') and prefix <= n and bool(init) == bool(prefix),
          'invalid class prefix')
    check(isinstance(heads, list) and heads, 'invalid constructor heads')
    slots = {}
    if tag != '-1':
        check(len(heads) == 1 and isinstance(heads[0], str) and
              not heads[0].isdigit(), 'unsupported discriminator')
        slots[natural(tag)] = True
    for i, rest, kinds in fields:
        index = natural(i)
        check(index not in slots and rest == '0', 'overlap or variable tail')
        slots[index] = field_class(kinds) != 'N'
    check(n == len(slots) and set(slots) == set(range(n)), 'gaps or size mismatch')

    # Validate each initialization against the actual output of filled.
    # A class prefix is delegated to its declared head initializer.
    done = set()
    while body != var:
        match body:
            case ['let', [[_, ['%store', x, slot, value]]], tail] if x == var:
                index = natural(slot)
                check(index in slots and index not in done, 'invalid record write')
                if slot == tag:
                    check(value == ['quote', heads[0]], 'unexpected discriminator')
                done.add(index)
            case ['let', [[_, [fn, x, _, _]]], tail] if x == var and fn == init and prefix and not done:
                done.update(range(prefix))
            case _:
                raise Unsupported('unrecognized initializer for ' + name)
        body = tail
    check(done == set(slots), 'missing record write')
    return n, sum(1 << i for i in slots if slots[i])


class Tracking(runtime.Program):
    def __init__(self, *args):
        super().__init__(*args)
        self.records = {}
        self.constructors = {}
        self.ids = {}
        self.raw = Counter()

    def expr(self, x, env):
        match x:
            case ['let', [[var, ['%record', *_] as alloc]], body]:
                descriptor = layout(var, alloc, body)
                name = alloc[2][1][0]
                check(self.constructors.setdefault(name, descriptor) == descriptor,
                      'conflicting layouts for ' + name)
                self.records[id(alloc)] = descriptor
            case ['%record', size, _]:
                check(id(x) in self.records, 'allocation outside constructor')
                index = self.ids.setdefault(self.records[id(x)], len(self.ids) + 1)
                return q('rt-record', size, index)
            case ['%alloc', _]:
                self.raw[self.active[-1]] += 1
        return super().expr(x, env)


def controls():
    # Alpha-renaming is allowed. A raw integer adjacent to a pointer must
    # remain untraced even when the same value happens to fit both slots.
    a = ['0', '0', ['int']]
    b = ['1', '0', ['ptr']]
    name = '=Probe%b1'
    def stores(i, j):
        return ['let', [['_', ['%store', name, i, 'a']]],
                ['let', [['_', ['%store', name, j, 'b']]], name]]

    def probe(fields, body, size='2', tag='-1', form='block', binding=name):
        meta = ['=Probe', 'Probe', form, [tag, ['Probe'], '0', []], fields]
        return layout(binding, ['%record', size, ['quote', meta]], body)

    ok = stores('0', '1')
    check(probe([a, b], ok) == (2, 2), 'bad pointer mask')
    for args in [([a, a], ok), ([a], ok), ([a, b], ok, '3'), ([a, b], ok, '2', '0'),
                 ([a, b], ok, '2', '-1', 'class'), ([a, b], ok, '2', '-1', 'block', '=Other'),
                 ([a, ['1', '1', ['ptr']]], ok), ([a, ['1', '0', ['unknown']]], ok),
                 ([a, b], stores('0', '0')), ([a, b], stores('0', '2')), ([a, b], name)]:
        try:
            probe(*args)
        except Unsupported:
            continue
        raise Unsupported('accepted invalid layout')


def verify(parser, runtime_path, constructor=Tracking):
    controls()
    program = runtime.lowered(parser, runtime_path, constructor)
    rendered = StringIO()
    with redirect_stdout(rendered):
        runtime.emit(program)
    text = rendered.getvalue()
    maps = list(program.ids)
    check(maps and len(maps) <= 65535, 'invalid descriptor count')
    # Existing QC data words are 16-bit. Exercise round trips beyond 64
    # fields, reserving descriptor zero for unclassified allocations.
    for n, mask in maps:
        words = [(mask >> i) & 65535 for i in range(0, n, 16)]
        check(n < 65536 and mask == sum(w << (16 * i) for i, w in enumerate(words)), 'bad packed map')
    def erase(match):
        n, index = map(int, match.groups())
        check(0 < index <= len(maps) and maps[index - 1][0] == n, 'bad physical descriptor')
        return q('rt-alloc', n)

    erased, typed = re.subn(r'\(rt-record (\d+) (\d+)\)', erase, text)
    check(typed > 0 and '(rt-record ' not in erased, 'unresolved constructor')
    baseline = Path('full.qc').read_bytes()
    check(erased.encode() == baseline, 'emitted program changed')
    raw = text.count('(rt-alloc ')
    check(raw == sum(program.raw.values()), 'unaccounted manual allocations')
    print(f'{typed} typed sites, {raw} opaque sites, {len(program.constructors)} constructors, '
          f'{len(maps)} layouts, largest {max(maps)[0]} fields')
    print(f'Erased QC matches all {len(baseline)} bytes, SHA256 {sha256(baseline).hexdigest()}')
    print('Opaque allocation owners:', ' '.join(sorted(program.raw)))
    return program


if __name__ == '__main__':
    {'overlay': overlay, 'verify': verify}[sys.argv[1]](*sys.argv[2:])
