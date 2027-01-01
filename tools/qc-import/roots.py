"""Emit the native root probe from real lexer bindings and their field declarations."""
from pathlib import Path
import sys

from lower import Lower, Unsupported, q, read, unpack


def reference(field):
    match field:
        case 'int':
            return False
        case 'sym' | 'float' | 'Source':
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


def main(path):
    bindings, roots = unpack(read(Path(path).read_text()))
    program = Lower(bindings)
    for name in roots:
        program.use(name)
    print(*program.out.values(), sep='\n')
    print(q('def', q('x-init'), *program.setup, 0))
    print(q('apart', q('obs-globals'),
            *(q('obs-edge', q('load8', room, 0)) for room in program.globals), 0))
    core = Path('qc/kernel/syntax/core.qc').read_text()
    for form in read('(' + core + ')'):
        match form:
            case ['data', name, [constructor, *_] as fields] if name == constructor:
                if name in ('Source', 'Token', 'Punct'):
                    print(layout(fields))
            case ['data', ['Puncts', 'bare'], ['Puncts', ['rows', ['block', ['rest', ['seq', 'Punct']]]]]]:
                print(q('def', q('obs-Puncts', 'w'), q('obs-layout', 'w', q('rt-len', 'w'), -1)))


if __name__ == '__main__':
    main(sys.argv[1])
