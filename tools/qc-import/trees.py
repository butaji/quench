"""Generate native structural checks against trees read by the upstream walker."""
import os
import subprocess
import sys

from lower import Lower, q, read
from oracle import quote

CASES = [
    ('script', 'const x = 2 + 3 * 4;'),
    ('script', 'const f = (x = 1) => x + 2;'),
    ('script', 'class C { #x = 1; get x(){return this.#x;} }'),
    ('script', 'if (true) throw new Error();'),
    ('script', 'function f(a) { return a; }'),
    ('script', 'async function f(o) { return await o?.x ?? 0; }'),
    ('script', 'let [a, ...b] = arr; const {x: y} = o;'),
    ('script', 'let [,a] = [1,2];'),
    ('script', 'const t = `Hi ${name}!`;'),
    ('script', '/[ab]+/ig.test("a");'),
    ('script', 'for (let i = 0; i < 3; ++i) { if (i) continue; }'),
    ('module', 'export const f = x => x;'),
]


def main():
    calls = [q('js-parse-whole', quote(text), '"input.js"', q('quote', goal))
             for goal, text in CASES]
    env = dict(os.environ, EXPAND='js-parser', RUN='1', ENTRY=q('list', *calls))
    result = subprocess.check_output(['target/release/qx'], env=env, timeout=20)
    trees = read(result.decode())
    lower = Lower({})
    for index, ((goal, text), tree) in enumerate(zip(CASES, trees, strict=True)):
        if tree[0] != 'Script':
            raise ValueError(f'unexpected tree for {text}')
        actual = q('x-js-parse-whole', lower.quote(text), lower.quote('input.js'), lower.quote(goal))
        print(q('closed', q(f'tree-{index}'), q('same-tree', actual, lower.quote(tree))))
    print('(def (tree-check) (if')
    for i in range(len(CASES)):
        print(f'(not (tree-{i})) {40 + i}')
    print('0))')
    print(f'{len(trees)} upstream syntax trees', file=sys.stderr)


if __name__ == '__main__':
    main()
