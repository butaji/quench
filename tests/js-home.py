#!/usr/bin/env python3
"""A server that asks only for what the engine has runs on the engine alone (qc/kernel/js-lean.qc); any other stays on Node's library. Both must answer the same bytes.
usage: python3 tests/js-home.py [QUENCH]"""
import os, re, signal, socket, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

QUENCH = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else 'target/quench-dev')
HEAD = 'import { createServer } from "node:http"; import { env } from "node:process"; const port = Number(env.PORT);\n'
GET = b'GET /a?b=1 HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n'
POST = b'POST /p HTTP/1.1\r\nHost: x\r\nConnection: close\r\nContent-Length: 5\r\n\r\nh\xc3\xa9lo'
CHUNKED = b'POST /p HTTP/1.1\r\nHost: x\r\nConnection: close\r\nTransfer-Encoding: chunked\r\n\r\n3\r\nabc\r\n2\r\nde\r\n0\r\n\r\n'
TWO = b'GET /1 HTTP/1.1\r\nHost: x\r\n\r\n' + GET
ASKS = [GET, POST, CHUNKED, TWO, GET.replace(b'GET', b'HEAD', 1), GET.replace(b'1.1', b'1.0', 1), GET.replace(b'Host: x\r\n', b'Host: x\r\nX-A: 1\r\nX-A: 2\r\nCookie: a=1\r\nCookie: b=2\r\n'), b'nonsense\r\n\r\n', b'GET / HTTP/1.1\r\nConnection: close\r\n\r\n']
# name, runs on the engine alone, program
SERVERS = [
    ('plain', True, 'createServer((q, r) => { r.end("hi " + q.url); }).listen(port);'),
    ('echo', True, 'createServer((q, r) => { let b = ""; q.setEncoding("utf8"); q.on("data", (d) => { b += d; }); q.on("end", () => { r.statusCode = 201; r.setHeader("X-Got", String(b.length)); r.end(q.method + " " + b + JSON.stringify(q.headers)); }); }).listen(port);'),
    ('head', True, 'createServer((q, r) => { r.writeHead(404, { "Content-Type": "text/plain", "Set-Cookie": ["a=1", "b=2"] }); r.write("one"); r.write("two"); r.end(); }).listen(port);'),
    ('empty', True, 'createServer((q, r) => { r.statusCode = q.method === "POST" ? 204 : 304; r.end(); }).listen(port);'),
    ('json', True, 'createServer(async (q, r) => { await null; r.setHeader("content-type", "application/json"); r.end(JSON.stringify({ a: [1, "é"], u: q.url })); }).listen(port);'),
    ('later', True, 'createServer((q, r) => { setTimeout(() => { r.end("later"); }, 5); }).listen(port);'),
    ('bytes', True, 'createServer((q, r) => { r.end(new Uint8Array([104, 105, 255])); }).listen(port);'),
    ('typed', True, 'interface A { readonly n: number }\nconst a: A = { n: 3 };\ncreateServer((q, r): void => { r.end(String(a.n)); }).listen(port);'),
    ('crash', True, 'createServer((q, r) => { throw new TypeError("bad thing"); }).listen(port);'),
    ('reject', True, 'createServer(async (q, r) => { throw new TypeError("bad thing"); }).listen(port);'),
    ('option', False, 'createServer({ keepAliveTimeout: 9 }, (q, r) => { r.end("hi"); }).listen(port);'),
    ('buffer', False, 'createServer((q, r) => { r.end(Buffer.from("hi")); }).listen(port);'),
    ('rest', False, 'createServer((q, r) => { r.end(q.rawTrailers.length + ""); }).listen(port);'),
]

def free():
    with socket.socket() as s:
        s.bind(('127.0.0.1', 0)); return s.getsockname()[1]

def ask(port, data):
    with socket.create_connection(('127.0.0.1', port), 5) as s:
        s.settimeout(5); s.sendall(data); got = b''
        try:
            while (part := s.recv(65536)): got += part
        except (ConnectionResetError, TimeoutError) as e: got += b'<' + type(e).__name__.encode() + b'>'
    return re.sub(rb'Date: [^\r]*', b'Date: D', got)

def run(folder, name, options):
    port = free(); env = {**os.environ, 'PORT': str(port), 'NODE_OPTIONS': options}; answers = []
    def begin():
        p = subprocess.Popen([QUENCH, name], cwd=folder, env=env, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
        try:
            for _ in range(500):
                try: socket.create_connection(('127.0.0.1', port), 1).close(); return p
                except OSError: time.sleep(0.01)
            raise SystemExit(f'{name}: no server')
        except BaseException:
            p.kill(); p.communicate()
            raise
    p = begin()
    try:
        if sys.platform == 'darwin':
            argv = subprocess.check_output(['ps', '-p', str(p.pid), '-o', 'command='], text=True).lstrip()
        else:
            argv = open(f'/proc/{p.pid}/cmdline', 'rb').read().decode(errors='replace')
        lean = not argv.startswith('node:')
        for data in ASKS:
            answers.append(ask(port, data)); time.sleep(0.02)
            if p.poll() is not None: answers.append(p.returncode); p = begin()
    finally:
        if p.poll() is None: p.kill()
        p.communicate()
    return lean, answers

def check(row):
    name, lean, text = row; file = name + ('.ts' if name == 'typed' else '.mjs'); bad = []
    with tempfile.TemporaryDirectory() as folder:
        open(f'{folder}/{file}', 'w').write(HEAD + text)
        (was, got), (_, want) = run(folder, file, ''), run(folder, file, '--throw-deprecation')
    if was != lean: bad.append(f'{name}: {"runs" if was else "does not run"} on the engine alone')
    return bad + [f'{name}: {g!r}\n   not {w!r}' for g, w in zip(got, want) if g != w] + ([f'{name}: other exits'] if len(got) != len(want) else [])

def compiled():
    """The same server as one binary runs on the engine alone too: Node's library takes more than 20 MB."""
    with tempfile.TemporaryDirectory() as folder:
        open(f'{folder}/s.mjs', 'w').write('import { readFileSync } from "node:fs";' + HEAD + 'const own = readFileSync("s.mjs");' + 'createServer((q, r) => { r.end(q.url === "/own" ? own : "hi"); }).listen(port);')
        subprocess.run([QUENCH, 'aot', 's.mjs', 'app'], cwd=folder, check=True); port = free()
        p = subprocess.Popen(['./app'], cwd=folder, env={**os.environ, 'PORT': str(port)})
        try:
            for _ in range(500):
                try: got = ask(port, GET.replace(b'/a?b=1', b'/own')); break
                except OSError: time.sleep(0.01)
            else: raise SystemExit('compiled: no server')
        finally:
            try: os.kill(p.pid, signal.SIGKILL)
            except ProcessLookupError: pass
            _, status, usage = os.wait4(p.pid, 0)
            p.returncode = os.waitstatus_to_exitcode(status)
            most = usage.ru_maxrss // 1024 if sys.platform == 'darwin' else usage.ru_maxrss
        return ([] if got.endswith(open(f'{folder}/s.mjs', 'rb').read()) else [f'compiled: {got!r}']) + ([] if most < 20000 else [f'compiled: {most} kB'])

with ThreadPoolExecutor(4) as pool: bad = [b for rows in pool.map(check, SERVERS) for b in rows] + compiled()
print('\n'.join(bad) or f'js-home: {len(SERVERS)} servers answer the same')
sys.exit(bool(bad))
