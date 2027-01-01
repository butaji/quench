"""Emit the native root probe from real lexer bindings and their field declarations."""
from pathlib import Path
import sys

from lower import Lower, Unsupported, q, read, unpack


def reference(field):
    match field:
        case 'int':
            return False
        case 'sym' | 'float' | 'Source' | 'WeakBody' | 'WeakItem':
            return True
        case ['or', *choices]:
            return any([reference(choice) for choice in choices])
        case _:
            raise Unsupported(f'unknown field type {field}')


def layout(declaration):
    # Single-constructor blocks have one word per declared field.
    name, *fields = declaration
    mask = sum(reference(f[1]) << i for i, f in enumerate(fields))
    if len(fields) >= 63:
        raise Unsupported('field mask too wide')
    return q('def', q('obs-' + name, 'w'), q('obs-layout', 'w', len(fields), mask))


def bridge(name, args, result):
    # A cast on an int local does not establish a val return ABI. Preserve
    # the declared type at the call boundary, before liveness is computed.
    formal, actual = [], []
    for i, ty in enumerate(args):
        v = f'a{i}'
        formal.append(q(v, 'val') if reference(ty) else v)
        actual.append(q('int', v) if reference(ty) else v)
    body = q('x-' + name, *actual)
    signature = q('typed-' + name, *formal)
    if reference(result):
        return q('apart', signature, 'val', q('val', body))
    return q('apart', signature, body)


class Probe(Lower):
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
    roots.extend([*table_roots, 'gc-dead-mode?'])
    for name in roots:
        program.use(name)
    print(*program.out.values(), sep='\n')
    print(q('def', q('x-init'), *program.setup, 0))
    print(q('apart', q('obs-globals'),
            *(q('obs-edge', q('load8', room, 0)) for room in program.globals), 0))
    weak_source = Path('qc/kernel/lib/weak.qc').read_text()
    for form in read('(' + weak_source + ')'):
        match form:
            case ['define', [name, *_], ['->', args, result], *_] if name in table_roots:
                print(bridge(name, args, result))
    core = Path('qc/kernel/syntax/core.qc').read_text()
    for form in read('(' + core + ')'):
        match form:
            case ['data', name, [constructor, *_] as fields] if name == constructor:
                if name in ('Source', 'Token', 'Punct'):
                    print(layout(fields))
            case ['data', ['Puncts', 'bare'], ['Puncts', ['rows', ['block', ['rest', ['seq', 'Punct']]]]]]:
                print(q('def', q('obs-Puncts', 'w'), q('obs-layout', 'w', q('rt-len', 'w'), -1)))


if __name__ == '__main__':
    main(*sys.argv[1:])
