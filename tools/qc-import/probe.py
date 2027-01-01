"""Discover top-level names in pinned files and report structural coverage."""
from pathlib import Path
import re
import sys

from lower import Lower, Unsupported, read, unpack


def names(path):
    # Input modules define one binding per define. The upstream expander
    # generates accessor names, which are selected separately by the caller.
    return re.findall(r'^\(define\s+\(?([^\s()]+)', Path(path).read_text(), flags=re.M)


def probe(path):
    bindings, roots = unpack(read(Path(path).read_text()))
    defs = dict(bindings)
    accepted = []
    for n in roots:
        lower = Lower(defs)
        try:
            lower.use(n)
        except Unsupported as ex:
            print(' -> '.join(lower.active + [str(ex)]), file=sys.stderr)
        else:
            accepted.append(n)
    print(' '.join(accepted))
    print(f'{len(accepted)}/{len(roots)} roots structurally supported', file=sys.stderr)


if __name__ == '__main__':
    if sys.argv[1] == 'names':
        print(' '.join(names(sys.argv[2])))
    elif sys.argv[1] == 'probe':
        probe(sys.argv[2])
    else:
        sys.exit('expected names SOURCE or probe EXPANSION')
