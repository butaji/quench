"""Check the static dependency boundary for a trusted runtime expansion."""
from pathlib import Path
import re
import sys

from lower import Lower, Unsupported, read, unpack


def inventory(path):
    bindings, roots = unpack(read(Path(path).read_text()))
    definitions = dict(bindings)
    seen, missing, primitives = set(), set(), set()
    lower = Lower({})

    def visit(x, scope):
        if isinstance(x, str):
            if x in scope or x.startswith('"') or x in ('#true', '#false') or re.match(r'-?\d', x):
                return
            if x not in definitions:
                missing.add(x)
            elif x not in seen:
                seen.add(x)
                visit(definitions[x], set())
            return
        if not x or x[0] == 'quote':
            return
        h, *args = x
        if h in ('fn', 'shift'):
            visit(args[1], scope.union(args[0] if h == 'fn' else [args[0]]))
            return
        if h == 'let':
            scope = scope.union(n for n, _ in args[0])
            for _, value in args[0]:
                visit(value, scope)
            visit(args[1], scope)
            return
        if isinstance(h, str) and h.startswith('%'):
            # Probe the real lowering rule in isolation, keeping literal widths.
            try:
                lower.expr([h, *(v if isinstance(v, str) and v.isdigit() else '0' for v in args)], {})
            except Unsupported:
                primitives.add(h)
        elif h not in ('if', 'reset'):
            visit(h, scope)
        for value in args:
            visit(value, scope)

    for root in roots:
        visit(root, set())
    print(*roots, f'visit {len(seen)}/{len(definitions)} bindings')
    for name in ('layout', 'shape', 'heap', 'os', 'syntax/js-regex'):
        text = Path('qc/kernel', name + '.qc').read_text()
        exports = set(re.findall(r'^\((?:define\s+\(?)?([^\s()]+)', text, re.M))
        group = missing.intersection(exports)
        print(name, len(group), *sorted(group))
        missing -= group
    print('unmapped primitive forms', len(primitives), *sorted(primitives))
    if missing:
        sys.exit('unlocated external names ' + ' '.join(sorted(missing)))


if __name__ == '__main__':
    inventory(sys.argv[1])
