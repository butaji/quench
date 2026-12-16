#!/usr/bin/env python3
"""Locate every hand-written site the derivation-debt scan counts (staged/derivation_debt.txt) plus
the behaviour scan's kinds (emit_hand, dispatch_op, dispatch_tier), grouped by enclosing function.
Output JSON lines: {file, fn, line (1-based line of the fn signature or the site), tokens:[...]}"""
import re, sys, json, os
root = sys.argv[1]
src = os.path.join(root, 'crates/quench-runtime/src')
debt = [l.split() for l in open(os.path.join(src, 'staged/derivation_debt.txt')) if l.strip() and not l.startswith('#')]
TAG = {'Operation': 'Operation::', 'Meaning': 'Meaning::', 'Class': 'Class::', 'JsDenotation': 'JsDenotation::', 'op': None, 'list': None, 'is': None}
def fns(code):
    out = []
    for m in re.finditer(r'\bfn\s+([A-Za-z_][A-Za-z0-9_]*)', code):
        i = code.find('{', m.end()); semi = code.find(';', m.end())
        if i < 0 or (0 <= semi < i): continue
        d = 0; j = i
        while j < len(code):
            c = code[j]
            if c == '{': d += 1
            elif c == '}':
                d -= 1
                if d == 0: break
            j += 1
        out.append((m.start(), j, m.group(1)))
    return out
def enclosing(fl, pos):
    best = None
    for s, e, n in fl:
        if s <= pos <= e and (best is None or s > best[0]): best = (s, e, n)
    return best
groups = {}
files = sorted({d[0] for d in debt})
by_file = {}
for f, tok, n in debt: by_file.setdefault(f, []).append((tok, int(n)))
EMIT_OK = ('/quench-emit/src/machine/', '/compiled/closed_code.rs')
TIER_OK = ('jit_mode.rs', 'quench-emit/src/jit_backend.rs', '/compiled/tier_model.rs')
def scan_file(f, toks):
    path = os.path.normpath(os.path.join(src, f))
    if not os.path.exists(path): return
    code = open(path).read()
    cut = code.find('\n#[cfg(test)]\nmod ')
    prod = code if cut < 0 else code[:cut]
    fl = fns(prod)
    def add(pos, tok):
        enc = enclosing(fl, pos)
        if enc: key = (path, enc[2], enc[0])
        else: key = (path, '<item>', prod.rfind('\n', 0, pos) + 1)
        groups.setdefault(key, []).append(tok)
    for tok, n in toks:
        kind, _, name = tok.partition(':')
        if kind in ('Operation', 'Meaning', 'Class', 'JsDenotation'):
            pats = [re.compile(r'(?<![A-Za-z0-9_])' + kind + r'::' + re.escape(name) + r'\b')]
        elif kind == 'op':
            pats = [re.compile(r'(?<![A-Za-z0-9_])(Op|index|[a-z_]+)::' + re.escape(name) + r'\b')]
        elif kind == 'is':
            pats = [re.compile(r'\.' + re.escape(name) + r'\(')]
        elif kind == 'list':
            pats = [re.compile(r'Op::' + re.escape(name) + r'\b')]
        elif tok == 'fn:lane_*':
            pats = [re.compile(r'\bfn lane_')]
        elif tok == 'fn:stencil_hand':
            for s, e, nm in fl:
                body = prod[s:e]
                if 'staged::' not in body and not re.search(r'step\w*_of\b|\bstep_', body):
                    add(s, 'fn:stencil_hand')
            continue
        else:
            pats = []
        for p in pats:
            for m in p.finditer(prod): add(m.start(), tok.replace(':', ' '))
    # behaviour kinds
    for s, e, nm in fl:
        body = prod[s:e]
        if re.search(r'step\w*_of\b', body): continue
        line = prod.rfind('\n', 0, s); prev = prod[max(0, line - 40):line]
        if '#[test]' in prev: continue
        if not any(x in path for x in EMIT_OK) and '.ins().' in body: groups.setdefault((path, nm, s), []).append('fn emit_hand')
        if re.search(r'(?<![A-Za-z0-9_])(Op|Class|Operation|Meaning|JsDenotation)::[A-Z]\w*[^,;]*?\s*(=>|\|)', body): groups.setdefault((path, nm, s), []).append('fn dispatch_op')
        if not any(path.endswith(x) or x in path for x in TIER_OK) and re.search(r'\b(Tier::(Base|Ahead|Quick|Ultra)|CompileLevel::\w+)', body): groups.setdefault((path, nm, s), []).append('fn dispatch_tier')
for f in files: scan_file(f, by_file[f])
done = {os.path.normpath(os.path.join(src, f)) for f in files}
for base in ['crates/quench-runtime/src', 'crates/quench-runtime-engine/src', 'crates/quench-compiled/src', 'crates/quench-node/src', 'crates/quench/src', 'crates/quench-bjit/stencils']:
    for dp, dn, fn_ in os.walk(os.path.join(root, base)):
        rel = os.path.relpath(dp, src)
        if any(rel.startswith(x) for x in ('staged', 'bytecode', 'compile')): continue
        for n in fn_:
            p = os.path.normpath(os.path.join(dp, n))
            if not n.endswith('.rs') or 'test' in n or 'test' in os.path.relpath(p, root).split('/')[-2] or p in done: continue
            scan_file(os.path.relpath(p, src), [])
for (path, nm, pos), toks in sorted(groups.items()):
    code = open(path).read()
    line = code.count('\n', 0, pos) + 1
    seen = []
    for t in toks:
        if t not in seen: seen.append(t)
    print(json.dumps({'file': os.path.relpath(path, root), 'fn': nm, 'line': line, 'tokens': seen}))
