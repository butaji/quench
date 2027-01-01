"""Emit the native root probe from real lexer bindings and their field declarations."""
from pathlib import Path
import sys

from layouts import check, field_class, surface_query
from lower import Lower, q, read, unpack


def kinds(group, types):
    # Resolve aliases, bare data and nested unions with the same Surface
    # rules as the layout audit. No local type-name table.
    def term(x):
        return q(*map(term, x)) if isinstance(x, list) else x

    names = dict.fromkeys(map(term, types))
    result = surface_query("""(fn (prog)
      (let ((t (types-of (root (shared prog)))))
        (map (fn (k) (kinds-of t k (quote ()))) (hd (rev prog (quote ()))))))""",
                           group, q(*names))
    classes = dict(zip(names, map(field_class, result), strict=True))
    return lambda ty: classes[term(ty)]


def probe_types(group, paths, program):
    fields, signatures, types = {}, {}, []
    for path in paths:
        for form in read('(' + Path('qc/kernel', path + '.qc').read_text() + ')'):
            match form:
                case ['data', name, [constructor, *items]] if name == constructor and name in ('Source', 'Token', 'Punct'):
                    fields[name] = [item[1] for item in items]
                    types.extend(fields[name])
                case ['data', ['Puncts', 'bare'], ['Puncts', ['rows', ['block', ['rest', ['seq', 'Punct']]]]]]:
                    print(q('def', q('obs-Puncts', 'w'), q('obs-layout', 'w', q('rt-len', 'w'), -1)))
                case ['define', [name, *params], ['->', args, result], *_] if name in program.defs:
                    # Checker-only types have no Surface kind here.
                    if result in ('never', 'truth') or 'truth' in args:
                        continue
                    check(len(params) == len(args) == len(program.defs[name][1]), 'ABI arity mismatch')
                    signatures[name] = args + [result]
                    types.extend(signatures[name])
    kind = kinds(group, types)
    for name, items in fields.items():
        check(len(items) < 63, 'field mask too wide')
        mask = sum((kind(t) != 'N') << i for i, t in enumerate(items))
        print(q('def', q('obs-' + name, 'w'), q('obs-layout', 'w', len(items), mask)))
    for name, sig in signatures.items():
        yield name, ''.join(map(kind, sig))


class Probe(Lower):
    def definition(self, how, key, formal, code):
        # Keep the untyped caller interface. Let QX see actual parameter
        # and return types across a non-inlined call into the native body.
        sig = self.signatures.get(key)
        if not sig or 'U' in sig or 'R' not in sig or len(formal) > 8:
            return super().definition(how, key, formal, code)
        self.typed.add(key)
        params, actual, probes, casts = [], [], [], []
        for v, k in zip(formal, sig[:-1], strict=True):
            if k == 'R':
                arg = self.tmp()
                params.append(q(arg, 'val'))
                actual.append(q('val', v))
                probes.append(q('obs-formal', q('int', arg)))
                casts.extend((v, q('int', arg)))
            else:
                params.append(v)
                actual.append(v)
        if casts:
            code = q('let', q(*casts), code)
        call = q('typed-' + key, *actual)
        typed = ['apart', q('typed-' + key, *params)]
        if sig[-1] == 'R':
            typed.append('val')
            code, call = q('val', code), q('int', call)
        return q(*typed, *probes, code) + '\n' + q(how, q(key, *formal), call)

    def expr(self, x, env):
        match x:
            case ['heap-weak!', w]:
                return q('rt-still', self.expr(w, env))
            case ['gc-live?', w, 'lo', 'fr', 'e']:
                return q('obs-live?', self.expr(w, env))
        return super().expr(x, env)


def main(path, weak):
    bindings, roots = unpack(read(Path(path).read_text()))
    tables, table_roots = unpack(read(Path(weak).read_text()))
    heap = dict(read('(' + Path('qc/kernel/heap.qc').read_text() + ')'))
    program = Probe([*bindings, *tables, *[(k, heap[k]) for k in ('WEAK-ANSWERS', 'gc-dead-mode?')]])
    program.typed = set()
    program.signatures = {'x-' + k: v for group, paths in
                          [('js-parser', ['syntax/core', 'syntax/js-lex']), ('js', ['lib/weak'])]
                          for k, v in probe_types(group, paths, program)}
    roots.extend([*table_roots, 'gc-dead-mode?'])
    for name in roots:
        program.use(name)
    print(*program.out.values(), sep='\n')
    print(q('def', q('x-init'), *program.setup, 0))
    print(q('apart', q('obs-globals'),
            *(q('obs-edge', q('load8', room, 0)) for room in program.globals), 0))
    check('x-lx-skip' in program.typed and 'x-wt-blank' in program.typed,
          'missing native argument or result probes')
    print(f'{len(program.typed)} typed direct function bodies', file=sys.stderr)
    check(program.signatures['x-wt-val'][-1] == 'U' and 'x-wt-val' not in program.typed,
          'mixed WeakItem was treated as a root')


if __name__ == '__main__':
    main(*sys.argv[1:])
