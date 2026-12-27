#!/usr/bin/env python3
"""node:http over real sockets: python3 tests/js-http.py QUENCH. A plain socket client, so no HTTP library hides a wrong byte."""
import atexit, json, os, re, socket, subprocess, sys, time
here = os.path.dirname(os.path.abspath(__file__))
p = subprocess.Popen([sys.argv[1], here + "/js-http.js"], stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
atexit.register(lambda: p.kill() if p.poll() is None else None)
port = int(p.stdout.readline().split()[-1])
class Conn:
    def __init__(self): self.s = socket.create_connection(("127.0.0.1", port), 10); self.f = self.s.makefile("rb")
    def send(self, *parts, wait=0.01):
        for x in parts: self.s.sendall(x.encode() if isinstance(x, str) else x); time.sleep(wait if len(parts) > 1 else 0)
        return self
    def read(self, head=False):
        first = self.f.readline().decode("latin1").rstrip("\r\n")
        if not first: return None
        fields = []
        while (l := self.f.readline()) not in (b"\r\n", b""): fields.append(tuple(l.decode("latin1").rstrip("\r\n").split(": ", 1)))
        h = {k.lower(): v for k, v in fields}; status = int(first.split()[1]); body = b""
        if head or status < 200 or status in (204, 304): pass
        elif h.get("transfer-encoding") == "chunked":
            while (n := int(self.f.readline(), 16)): body += self.f.read(n); assert self.f.read(2) == b"\r\n"
            assert self.f.readline() == b"\r\n"
        elif "content-length" in h: body = self.f.read(int(h["content-length"]))
        else: body = self.f.read()
        return first, fields, body
def ask(path, body=b"", method="POST", more=""): return b"%s %s HTTP/1.1\r\nHost: x\r\n%sContent-Length: %d\r\n\r\n" % (method.encode(), path.encode(), more.encode(), len(body)) + body
def same(got, want, what):
    if got != want: print("js http: %s: got %.300r, want %.300r" % (what, got, want)); p.kill(); sys.exit(1)
def body(raw, want, what, conn=None): c = conn or Conn(); r = c.send(raw).read(); same(r and r[2], want, what); return r
def refused(raw, status, what):
    c = Conn(); r = c.send(raw).read(); same(r and int(r[0].split()[1]), status, what); same(c.f.read(), b"", what + ": closed")

c = Conn()
for i in range(3): body(ask("/echo", b"n%d" % i), b"POST n%d" % i, "keep-alive", c)
c.send(ask("/echo", b"1") + ask("/parts") + ask("/nothing") + ask("/echo", b"4"))
same([c.read()[2] for _ in range(4)], [b"POST 1", "onetw\u00f6\U0001F600".encode(), b"Not Found /nothing", b"POST 4"], "pipelined, in order")
c.send(b"".join(ask("/echo", b"%d" % i) for i in range(3000)))
same([c.read()[2] for i in range(3000)], [b"POST %d" % i for i in range(3000)], "3000 pipelined")
raw = ask("/for", "h\u00e9llo".encode())
same(Conn().send(*[raw[i:i + 1] for i in range(len(raw))], wait=0.0005).read()[2], "H\u00c9LLO".encode(), "one byte at a time")
chunked = b"POST /echo HTTP/1.1\r\nHost: x\r\nTransfer-Encoding: chunked\r\n\r\n"
c = Conn(); body(chunked + b"3\r\nabc\r\n1F;x=y\r\n" + b"d" * 31 + b"\r\n0\r\nTrail: 1\r\n\r\n" + ask("/echo", b"next"), b"POST abc" + b"d" * 31, "chunked", c); same(c.read()[2], b"POST next", "after chunked")
same(Conn().send(chunked, "3\r", "\nab", "c\r\n0", "\r\n\r\n").read()[2], b"POST abc", "chunked, split")
body(ask("/bytes", bytes(range(256))), bytes(range(255, -1, -1)), "bytes"); body(ask("/for", b"abc"), b"ABC", "for await"); body(ask("/pipe", b"through"), b"through", "pipe")
body(ask("/echo", b"a\xff\xe2\x82b"), "POST a\ufffd\ufffdb".encode(), "invalid UTF-8")
big = b"0123456789" * 300000
body(ask("/pipe", big), big, "3 MB both ways"); body(ask("/big"), b"x" * (8 << 20), "8 MB with drain")
r = body(ask("/bad"), b"TypeError TypeError TypeError TypeError", "header injection"); same("x-in" in {k.lower() for k, _ in r[1]}, False, "no injected header")
r = Conn().send(ask("/headers", more="A: 1\r\na: 2\r\nCookie: x=1\r\nCookie: y=2\r\nL: \xe9\r\n".encode("latin1").decode("latin1"))).read()
same(r[0], "HTTP/1.1 201 Made", "status line"); same([v for k, v in r[1] if k in ("X-List", "Set-Cookie", "Content-Type")], ["a", "b", "c=1", "d=2", "application/json"], "header lists")
h = json.loads(r[2]); same([h["a"], h["cookie"], h["host"]], ["1, 2", "x=1; y=2", "x"], "joined headers")
same(bool(re.fullmatch(r"\w{3}, \d\d \w{3} \d{4} \d\d:\d\d:\d\d GMT", dict(r[1])["Date"])), True, "date")
c = Conn(); same(c.send(ask("/echo", method="HEAD")).read(head=True)[0], "HTTP/1.1 200 OK", "HEAD"); body(ask("/none"), b"", "204", c); body(ask("/twice"), b"1", "headers after end", c); body(ask("/peer"), b"127.0.0.1 1.1", "still in step", c)
c = Conn(); r = c.send("GET /peer HTTP/1.0\r\n\r\n").read(); same((r[2], dict(r[1])["Connection"], c.f.read()), (b"127.0.0.1 1.0", "close", b""), "HTTP/1.0")
c = Conn(); c.send(ask("/peer", more="Connection: close\r\n")).read(); same(c.f.read(), b"", "connection: close")
c = Conn(); c.send(b"POST /echo HTTP/1.1\r\nHost: x\r\nExpect: 100-continue\r\nContent-Length: 2\r\n\r\n"); same(c.read()[0], "HTTP/1.1 100 Continue", "expect"); same(c.send("ok").read()[2], b"POST ok", "after 100")
H = b" HTTP/1.1\r\nHost: x\r\n"
for raw, status, what in [(b"POST /" + H + b"Content-Length: 1\r\nTransfer-Encoding: chunked\r\n\r\n", 400, "both framings"), (b"POST /" + H + b"Content-Length: 1\r\nContent-Length: 2\r\n\r\n", 400, "two lengths"),
    (b"POST /" + H + b"Content-Length: +1\r\n\r\n", 400, "signed length"),
    (b"GET /" + H + b"A : 1\r\n\r\n", 400, "space before colon"), (b"GET /" + H + b"A: 1\r\n b\r\n\r\n", 400, "folded"), (b"GET /" + H + b"A: 1\nB: 2\r\n\r\n", 400, "bare LF"), (b"GET /" + H + b"A: \x00\r\n\r\n", 400, "NUL"),
    (b"GET / HTTP/1.1\r\n\r\n", 400, "no Host"), (b"nonsense\r\n\r\n", 400, "nonsense"),
    (b"GET /" + H + b"A: " + b"a" * 17000, 431, "long head")]: refused(raw, status, what)
for raw in [b"POST /" + H + b"Transfer-Encoding: gzip, chunked\r\n\r\n", b"POST /" + H + b"Transfer-Encoding: chunked\r\n\r\n-1\r\n", b"GET  / HTTP/1.1\r\nHost: x\r\n\r\n", b"GET / HTTP/2.0\r\nHost: x\r\n\r\n"]:
    same(int(Conn().send(raw).read()[0].split()[1]), 404, "as Node: answered from the head")
c = Conn(); c.send(ask("/hang")); time.sleep(0.05); c.s.setsockopt(socket.SOL_SOCKET, socket.SO_LINGER, b"\1\0\0\0\0\0\0\0"); c.f.close(); c.s.close(); time.sleep(0.05); body(ask("/lost"), b"[false]", "a lost client")
many = [Conn() for _ in range(200)]
for c in many: c.send(ask("/echo", b"m"))
same([c.read()[2] for c in many], [b"POST m"] * 200, "200 connections")
def fds():
    if sys.platform == "darwin":
        rows = subprocess.check_output(["lsof", "-nP", "-p", str(p.pid), "-Ff"])
        return len(re.findall(rb"^f[0-9]+$", rows, re.M))
    return len(os.listdir("/proc/%d/fd" % p.pid))
before = fds()
for c in many: c.f.close(); c.s.close()
time.sleep(0.2); same(before - fds(), 200, "sockets closed")
idle = Conn(); idle.send(ask("/peer")).read(); same(Conn().send(ask("/close")).read()[2], b"bye", "close"); same(idle.f.read(), b"", "idle connection closed")
same((p.stdout.read(), p.wait(10)), (b"closed false\n", 0), "end"); print("js http ok")
