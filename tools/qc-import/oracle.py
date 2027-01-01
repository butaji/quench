"""Emit minimal QC assertions from the pinned lexer's token stream."""
import json
import os
import subprocess
import sys
from lower import read

# The lexical goal is supplied by the parser. Specify the exact rescan
# position per source so division and ordinary braces stay ordinary tokens.
cases = [
    ("#!/usr/bin/env node\nconst x = 1234 + 5;", None),
    ("let π = 'α\\u{1F638}'; /*\n */ π ??= 3;", None),
    ("function f(a){return a / 2 ** 3;}", None),
    ("const re = /[a/]b+/ig;", 'regex'),
    ("const s = `a\\n${name}b`;", 'template'),
    ("class X { #private; x = this?.y; }", None),
    ("// comment\n\\u0061 => a !== 0 && a >>> 1", None),
    ("<!-- comment\nfoo\u2028++bar", None),
    ("var n = 9999999999999999999999999n;", None),
]


def quote(s):
    return json.dumps(s, ensure_ascii=False)


def sym(value):
    return '(rt-sym ' + quote(bytes(map(int, value)).decode()) + ')'


def source(text, goal):
    pos = text.encode().index(b'/' if goal == 'regex' else b'}') if goal else -1
    token = f'(if (%eq (tstart raw) {pos}) ({goal}-rest raw) raw)' if goal else 'raw'
    return f"""(let scan ((raw (tok-first (js-src {quote(text)} 1))))
      (let* ((t {token}) (h (theld t))
             (fields (list (codes-from (tkind t) 0) (codes-from (tword t) 0)
                           (if (sym? h) (codes-from h 0) h)
                           (tstart t) (tend t) (tprev t) (tmore t) (trank t))))
        (if (%eq? (tkind t) (quote <eof>)) (list fields) (%cons fields (scan (nx t))))))"""


def main():
    entry = '(list ' + ' '.join(source(*case) for case in cases) + ')'
    result = subprocess.check_output(['target/release/qx'], timeout=15,
                                     env=dict(os.environ, EXPAND='js-parser', ENTRY=entry, RUN='1'))
    streams = read(result.decode())
    for i, ((text, goal), stream) in enumerate(zip(cases, streams, strict=True)):
        print(f'(closed (stream-{i}) (let (s (x-js-src (rt-sym {quote(text)}) 1))')
        for j, (kind, word, held, start, end, prev, more, rank) in enumerate(stream):
            token = '(x-nx t)' if j else '(x-tok-first s)'
            if goal and bytes(map(int, kind)) == f'<{goal}>'.encode() and (
                    goal == 'regex' or text.encode()[int(start)] == ord('}')):
                token = f'(x-{goal}-rest {token})'
            value = sym(held) if isinstance(held, list) else held
            print(f'(let (t {token}) (and (token-value? t {sym(kind)} {sym(word)} {value})')
            print(f' (token-span? t s {start} {end} {prev} {more} {rank})')
        if bytes(map(int, stream[-1][0])) != b'<eof>':
            raise ValueError('incomplete oracle stream')
        print('1' + '))' * (len(stream) + 1))
    print('(def (oracle-check unused) (if')
    for i in range(len(cases)):
        print(f' (not (stream-{i})) {i + 20}')
    print(' 0))')
    print(f'{len(cases)} experimental streams, {sum(map(len, streams))} tokens', file=sys.stderr)


if __name__ == '__main__':
    main()
