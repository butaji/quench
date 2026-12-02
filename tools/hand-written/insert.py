#!/usr/bin/env python3
import json, sys, os, collections
root = sys.argv[1]
LANE = ('compiled/lane_region', 'compiled/lane_unit', 'compiled/osr_loop', 'compiled/osr_compile', 'compiled/lane_compile', 'compiled/numeric_image', 'compiled/static_loops')
def label(t):
    return {'fn lane_*': 'lane handler', 'fn emit_hand': 'emits machine code by hand', 'fn dispatch_op': 'dispatches per opcode or row', 'fn dispatch_tier': 'branches per tier', 'fn stencil_hand': 'stencil row without its staged step'}.get(t, t)
L = [json.loads(l) for l in open(sys.argv[2])]
by = collections.defaultdict(list)
for x in L: by[x['file']].append(x)
for f, xs in by.items():
    p = os.path.join(root, f); lines = open(p).read().split('\n')
    lane = any(k in f for k in LANE)
    for x in sorted(xs, key=lambda x: -x['line']):
        i = x['line'] - 1
        ind = lines[i][:len(lines[i]) - len(lines[i].lstrip())]
        tag = ind + '// HAND-WRITTEN [' + '; '.join(label(t) for t in x['tokens']) + ']'
        if lane:
            block = [tag, ind + '// Why: the u-jit lane lowering decides this instruction\'s meaning itself instead of projecting its staged row.',
                     ind + '// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.']
        else:
            block = [tag, ind + '// Why: TODO-WHY', ind + '// Delete by: TODO-HOW']
        lines[i:i] = block
    open(p, 'w').write('\n'.join(lines))
print(len(L), 'sites in', len(by), 'files')
