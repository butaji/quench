"""Link two separately expanded modules into one minimal QC image."""
from pathlib import Path
import sys

from lower import Lower, RUNTIME, FLOAT_OPS, Unsupported, q, read, unpack

CORE = Path('qc/kernel')
HEAP = ('heap-small! heap-pace! heap-on-watch! on-overflow gc-at gc-st gc-set '
        'heap-finalize! heap-ready! gc-new-fins gc-fins gc-put! PACE-SHIFT LARGE-FROM heap-budget!').split()
TEXT = 'os.revbytes os-size os-revbytes os-move os-text os-mark-ascii os-ascii-at'.split()
ADAPTERS = {n: 'rt-' + n.rstrip('!') for n in
            'after-copies heap-inner! heap-behead! gc-used real-file on-linux ag-now sys-poll'.split()}
ADAPTERS['data-text'] = 'rt-data-read'
ADAPTERS['heap-weak!'] = ADAPTERS['heap-still!'] = 'rt-still'
for name in ("id-start?", "id-part?"):
    ADAPTERS[name] = ADAPTERS["rx-" + name] = "js-" + name
UNAVAILABLE = set(('os-die os-fork os-stack-room? heap-apart os-cwd os-env-list os-map-shared '
                   'os-fork-beside os-map-code os-icache-flush gc-point heap-full! '
                   '%sys-call %syscall %sys-read %sys-write %sys-enter %sys-keep %sys-own %exit '
                   '%madvise').split())
MEMORY = {'%write', '%read', '%move', '%peek', '%poke', '%word'}


def fused_cps(loop):
    """Keep the upstream UTF-16 traversal, changing only its byte accumulator."""
    # Sizing and writing traverse the same immutable inputs. Never duplicate
    # arbitrary calls or a read of the old accumulator if the source changes.
    def pure(x):
        if isinstance(x, str):
            return x in ('cps', '0')
        return x and x[0] in ('if', '%null?', '%said-bool', '%car', '%cdr',
                              'u16-pair-here?', 'u16-pair') and all(map(pure, x[1:]))

    def step(x):
        match x:
            case ['cps-push', tail, ['utf8-push', cp, 'acc']] if pure(tail) and pure(cp):
                return ['cps-write', 'dst', tail, ['%utf8-at', 'dst', cp, 'acc']]
        raise Unsupported('unexpected cps-push step')

    match loop:
        case ['fn', ['cps', 'acc'], ['if', ['%null?', 'cps'] as end, 'acc', ['if', test, yes, no]]] if pure(test):
            return ['fn', ['dst', 'cps', 'acc'], ['if', end, 'acc', ['if', test, step(yes), step(no)]]]
    raise Unsupported('unexpected cps-push loop')


def link(parser, runtime):
    """Rename only conflicting parser bindings and their dependent definitions."""
    def rename(x, names):
        if isinstance(x, str):
            return names.get(x, x)
        if not x or x[0] == 'quote':
            return x
        if x[0] in ('fn', 'shift', 'let'):
            h, args, body = x
            bound = [k for k, _ in args] if h == 'let' else [args] if h == 'shift' else args
            local = {k: v for k, v in names.items() if k not in bound}
            if h == 'let':
                args = [[k, rename(v, local)] for k, v in args]
            return [h, args, rename(body, local)]
        return [rename(y, names) for y in x]

    names = {}
    while True:
        conflicts = [k for k in parser if k in runtime and k not in names
                     and rename(parser[k], names) != runtime[k]]
        if not conflicts:
            break
        names.update((k, 'parser-' + k) for k in conflicts)
    result = {names.get(k, k): rename(v, names) for k, v in parser.items()}
    result.update(runtime)
    # Only the direct producer/consumer pair can avoid materializing a byte list.
    match result['str-of-cps']:
        case ['fn', ['cps'], ['if', a, x, ['if', b, y, ['tbuild', ['cps-push', 'cps', ['quote', []]]]]]] if 'cps-write' not in result:
            result['cps-write'] = fused_cps(result['cps-push'])
            result['str-of-cps'] = ['fn', ['cps'], ['if', a, x, ['if', b, y, ['%cps-text', 'cps']]]]
        case _:
            raise Unsupported('unexpected str-of-cps consumer')
    # Interpose only at the requested call sites. Preserve the original callee
    # for the wrappers, and reject drift rather than losing diagnostics.
    for caller, old, new in [('common-new', 'common-run', 'node-common-run'),
                             ('common-run', 'require-made', 'node-require'),
                             ('file-read', 'file-failed', 'node-file-failed'),
                             ('stmts-go', 'statement-of', 'list-statement'),
                             ('js-run-end', 'uncaught', 'import-uncaught'),
                             ('js-run-end', 'report-rejections', 'import-rejections'),
                             ('mod-compile', 'mod-run-fn', 'import-mod-run')]:
        wrapped = rename(result[caller], {old: new})
        if wrapped == result[caller]:
            raise Unsupported('missing call boundary ' + old)
        result[caller] = wrapped
    for module, needed in [('layout', None), ('shape', None), ('heap', HEAP), ('os', TEXT)]:
        bindings = dict(read('(' + (CORE / (module + '.qc')).read_text() + ')'))
        for k in needed or bindings:
            if k in result and result[k] != bindings[k]:
                raise Unsupported('conflicting core definition ' + k)
            result[k] = bindings[k]
    return result


class Program(Lower):
    # Keep a single checked QC body per runtime function. Specializing on
    # recursive higher-order calls would create unbounded versions.
    specialize = False
    direct = indirect = 'apart'

    def __init__(self, parser, runtime):
        self.runtime = runtime.keys()
        # Module builders come from the pinned QC registrations, independent
        # of the order in which their clients are lowered.
        self.modules = set()
        for value in runtime.values():
            match value:
                case ['fn', _, ['let', _, ['built-in-by', _, ['quote', _], str(builder)]]]:
                    self.modules.add(builder)
        self.inline = set()
        super().__init__(link(parser, runtime))

    def native(self, constructor, args, env):
        """Bind a Builtin's immutable QC validators and algorithm at lowering.
        Guest lookup, argument order, throws and invocation remain in the
        original definitions. Dynamic QC procedures retain normal dispatch.
        """
        match self.defs.get(constructor):
            case ['fn', [name, arity, *xs], ['let', [[field, [str(run), *ys]]], body]] if xs == ys:
                if not self.mentions('=Builtin', body) or len(args) != 2 + len(xs):
                    return
                if any(self.mentions(x, body) for x in xs) or run in [name, arity, *xs]:
                    return
                match self.defs.get(run):
                    case ['fn', ps, ['fn', _, _] as method] if len(ps) == len(xs):
                        fixed = [self.function(v, env) for v in args[2:]]
                        if all(fixed):
                            a, b = self.tmp(), self.tmp()
                            fn = self.function(method, dict(zip(ps, fixed)))
                            self.inline.update('x-' + f.name for f in [fn, *fixed] if f.name in self.local)
                            scope = {name: a, arity: b, field: fn}
                            return q('let', q(a, self.expr(args[0], env), b, self.expr(args[1], env)),
                                     self.expr(body, scope))

    def definition(self, how, key, formal, code):
        return super().definition('def' if key in self.inline else how, key, formal, code)

    def guard(self, name, actual):
        # Parser resets are abortive. Runtime resets enclose dynamic calls
        # which may return a suspended continuation to the caller.
        owner = next(k for k in reversed(self.active) if k not in self.local)
        if owner in self.runtime:
            return q('cont-reset', name, actual)
        return super().guard(name, actual)

    def stop(self, name):
        return q('rt-unsupported', '"' + self.active[-1] + ' ' + name + '"')

    def expr(self, x, env):
        if isinstance(x, str):
            if x not in env and x not in self.defs and (x.startswith('SYS-') or x in ('HERE', 'TO-READ')):
                return self.stop(x)
        elif x and isinstance(x[0], str):
            h, *a = x
            if self.active and self.active[-1] in self.modules and h not in env:
                code = self.native(h, a, env)
                if code:
                    return code
            if h == 'shift' and self.mentions(a[0], a[1]):
                # lang.qc represents suspension as (tag value . continuation).
                # Only this one-shot protocol can use the native stack adapter.
                match a:
                    case [k, ['%cons', tag, ['%cons', value, tail]]] if tail == k:
                        if not self.mentions(k, [tag, value]):
                            return q('cont-yield', self.expr(tag, env), self.expr(value, env))
                raise Unsupported('unsupported resumable shift')
            if h == 'native-fn' and self.active[-1] == 'realm-host!' and a[0] == ['quote', 'gc']:
                # Test262 INTERPRETING.md requires a catchable exception if
                # the host cannot collect. Replace the shell's empty hook.
                match a:
                    case [name, '0', ['fn', args, ['quote', []]]]:
                        error = ['throw-type', ['quote', '"Garbage collection is unavailable"']]
                        x = [h, name, '0', ['fn', args, error]]
                    case _:
                        raise Unsupported('unexpected host collection hook')
            if h == '%cps-text':
                self.use('cps-write')
                self.use('os-mark-ascii')
                return q('rt-cps-text', self.expr(a[0], env))
            if h in MEMORY:
                return q('rt-' + h[1:], *(q('int', self.expr(v, env)) for v in a))
            if h in ADAPTERS:
                return q(ADAPTERS[h], *(self.expr(v, env) for v in a))
            if h == '%sys-call' and a[0] == 'SYS-IOCTL':
                return q('rt-on-linux', 16, self.expr(a[1], env))
            if h == '%exit' and self.active[-1] in ('exit-with', 'process-exit'):
                # Only Node owns its CLI status. Other goals must not let
                # guest code turn incomplete host checks into a passing run.
                return q('if', q('node-mode?'), q('sys', 231, self.expr(a[0], env)), self.stop(h))
            if h == '%node-mode':
                return q('node-mode?')
            if h in ('os-cwd', 'os-env-list'):
                return q('if', q('node-mode?'), q('rt-node-' + h[3:]), self.stop(h))
            if h == '%sys-read' and self.active[-1] == 'file-now':
                p = self.expr(a[0], env)
                return q('if', q('node-mode?'), q('rt-node-read', p), q('rt-module-probe', p))
            if h in ('%sys-read', 'path-there?') and next(k for k in reversed(self.active) if k not in self.local) == 'fs-made':
                op = 'rt-node-read' if h == '%sys-read' else 'rt-node-exists'
                return q('if', q('node-mode?'), q(op, self.expr(a[0], env)), self.stop(h))
            if h == '%sys-read' and self.active[-1] == 'mod-new':
                # Preserve the type paired with the path by upstream key-split.
                match a:
                    case [['%car', str(parts)]]:
                        return q('rt-module-file', self.expr(a[0], env), self.expr(['%cdr', parts], env))
                raise Unsupported('unexpected module key')
            if h == '%said-float':
                return self.expr(a[0], env)
            if h == '%bitsf':
                return q('rt-float', self.expr(a[0], env))
            if h == '%fle':
                return q('f<=', *(q('num', q('rt-bits', self.expr(v, env))) for v in a))
            if h in UNAVAILABLE:
                return self.stop(h)
        return super().expr(x, env)


def lowered(parser, runtime, constructor=Program):
    RUNTIME.update(('seg-ask seg-mark seg-bind state word poke peek addr block-at ptr? small? '
                    'head read write put32 put64 get32 get64 grown copy move blank sys-clock '
                    'sbits single frem fpow sys-env sys-args clock f32 utf8-at').split())
    FLOAT_OPS['%fsqrt'] = 'fsqrt'
    sys.setrecursionlimit(30000)

    def load(path):
        return dict(unpack(read(Path(path).read_text()))[0])

    p = constructor(load(parser), load(runtime))
    try:
        # As in heap-boot, initialize the two lists. Only a collector may
        # move registered objects onto the ready list.
        for slot in ('S-FIN-NEW', 'S-FIN-READY'):
            p.setup.append(p.expr(['gc-set', slot, ['quote', []]], {}))
        p.use('js-parse-whole')
        p.use('run-import')
        p.use('run-node')
    except Unsupported as e:
        raise Unsupported(' -> '.join(p.active[-14:] + [str(e)])) from None
    return p


def emit(p):
    print('(use "js/import/statements.qc")')
    print(*p.out.values(), sep='\n')
    calls = []
    for i in range(0, len(p.setup), 20):
        name = q('x-start-' + str(i))
        print(q('apart', name, *p.setup[i:i+20], 0))
        calls.append(name)
    print(q('def', q('x-init'), *calls, 0))


if __name__ == '__main__':
    emit(lowered(*sys.argv[1:]))
