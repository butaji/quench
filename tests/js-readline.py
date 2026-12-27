#!/usr/bin/env python3
"""A program that only reads lines runs on the small runtime (qc/kernel/js-lib-readline.qc), any other on Node's library. Both must answer the same bytes, from a pipe and at a terminal.
usage: python3 tests/js-readline.py [QUENCH]"""
import ctypes, fcntl, multiprocessing, os, pty, select, signal, struct, subprocess, sys, tempfile, termios, time

QUENCH = os.path.abspath(sys.argv[1] if len(sys.argv) > 1 else 'target/quench-dev')
RL = 'const readline = require("node:readline"); const rl = readline.createInterface({ input: process.stdin, output: process.stdout, prompt: "> ", completer: (l) => { const all = ["help", "history", "echo"], hits = all.filter((c) => c.startsWith(l)); return [hits.length ? hits : all, l]; }, historySize: 9 });\n'
# name, runs on the small runtime, program
PROGRAMS = [
    ('shell', True, RL + 'rl.on("line", (l) => { if (l === "quit") { rl.close(); return; } console.log(l.toUpperCase()); rl.prompt(); }); rl.on("close", () => { console.log("bye"); }); rl.prompt();'),
    ('asks', True, RL + 'rl.on("pause", () => console.log("[pause]")).on("resume", () => console.log("[resume]")); rl.question("a? ", (a) => { rl.question("b? ", (b) => { console.log(`${a}+${b}`); rl.pause(); setTimeout(() => { rl.resume(); rl.close(); try { rl.question("c", () => {}); } catch (e) { console.log(e.code + " " + e.message); } }, 9); }); });'),
    ('lines', True, 'const { createInterface } = require("readline"); const all = []; const r = createInterface({ input: process.stdin }); r.on("line", (l) => { all.push(l); }); r.once("close", () => { console.log(JSON.stringify(all)); });'),
    ('late', True, 'const r = require("readline"); const l = r.createInterface({ input: process.stdin, output: process.stdout, completer: (s, done) => { setTimeout(() => { done(null, [["one", "once"], s]); }, 1); } }); l.on("line", (s) => { console.log(String(s.length)); }); l.on("SIGINT", () => { process.stdout.write("int\\n"); l.close(); });'),
    ('stops', True, 'const r = require("readline").createInterface({ input: process.stdin }); r.on("close", () => console.log("close")); r.on("pause", () => console.log("pause")); r.on("line", async (l) => { console.log("%s".length + l); if (l === "one") { r.pause(); setTimeout(() => { r.resume(); }, 30); } if (l === "b") { await null; r.pause(); } });'),
    ('crash', True, RL + 'rl.on("line", (l) => { if (l === "x") throw new Error("bad"); rl.prompt(); }); rl.prompt();'),
    ('each', False, 'const r = require("readline").createInterface({ input: process.stdin }); (async () => { for await (const l of r) console.log(l + "!"); })();'),
    ('sync', False, 'const fs = require("fs"); fs.writeSync(1, "sync\\n");'),
    ('state', False, RL + 'rl.on("line", () => { console.log(String(rl.line.length)); });'),
]
PIPED = [b'', b'one\ntwo\n', b'a\r\nb\rc\n\nd', b'h\xc3\xa9\xf0\x9f\x98\x80\n\xe2\x82\n\xff\n', b'x\xe2\x80\xa8y\nquit\nz\n', b'\r', b'\r\n\r\r\n', b'w' * 200000 + b'\nq\n']
UP, DOWN, LEFT = '\x1b[A', '\x1b[B', '\x1b[D'
KEYS = {
    'shell': [['add 1\r', 'quit\r'], ['helo', LEFT, 'l\r', UP, UP, DOWN, '\r', 'quit\r'], ['h\t', '\t', 'e\t\r', '\t', '\t', 'quit\r'], ['one two three', '\x17', '\x15', '\x19', '\x01', 'X', '\x05', 'Y\r', 'quit\r'],
              ['abc', '\x03'], ['ab', '\x01', '\x04', '\r', '\x04'], ['\u65e5\u672c\u00e9\U0001f600', LEFT, LEFT, 'x', '\x7f', '\r', 'quit\r'], ['w' * 70, '\x01', 'Q', '\x05', 'z\r', 'quit\r'],
              ['foo bar baz', '\x1bb', '\x1bb', '\x1bd', '\x1bf', '!\r', 'quit\r'], ['abc', '\x1f', '\x1f', '\x1e', '\r', 'quit\r'], ['one\rtwo\rthree\r', 'quit\r'], ['r' * 30, 20, '\r', 'quit\r'], ['abcd', LEFT, LEFT, '\x1b[3~', '\x08', '\r', 'quit\r']],
    'crash': [['a\r', 'x\r']], 'asks': [['1\r', '2\r']], 'late': [['o\t', '\t', '\t', '\r', '\x04'], ['a\r', '\x03']],
}

def piped(command, data):
    r = subprocess.run(command, input=data, capture_output=True, timeout=20)
    return r.returncode, r.stdout, r.stderr

def typed(command, keys):
    pid, fd = pty.fork()
    if pid == 0:
        os.environ['TERM'] = 'xterm'; time.sleep(0.05); os.execv(command[0], command)
    size = lambda columns: fcntl.ioctl(fd, termios.TIOCSWINSZ, struct.pack('HHHH', 24, columns, 0, 0))
    # Open the PTY slave to inspect queued input. macOS exposes ptsname via libc.
    if hasattr(os, 'ptsname'):
        pts = os.ptsname(fd)
    elif os.path.isdir('/proc'):
        number = struct.unpack('I', fcntl.ioctl(fd, 0x80045430, bytes(4)))[0]
        pts = f'/dev/pts/{number}'
    else:
        libc = ctypes.CDLL(None)
        libc.ptsname.restype = ctypes.c_char_p
        pts = os.fsdecode(libc.ptsname(fd))
    side = os.open(pts, os.O_RDWR | os.O_NOCTTY)
    size(40); out = b''
    def idle():
        """All that was typed is read, and each thread of the program sleeps: where they stand, or None."""
        if os.path.isdir('/proc'):
            try:
                if open(f'/proc/{pid}/stat').read().rsplit(')', 1)[1].split()[0] == 'Z': return 'gone'
                if struct.unpack('i', fcntl.ioctl(side, termios.FIONREAD, bytes(4)))[0]: return None
                rows = [open(f'/proc/{pid}/task/{t}/stat').read().rsplit(')', 1)[1].split() for t in os.listdir(f'/proc/{pid}/task')]
            except OSError: return 'gone'
            return [r[11:13] for r in rows] if all(r[0] in 'SZ' for r in rows) else None
        listing = subprocess.run(['ps', '-M', '-p', str(pid)], capture_output=True, text=True).stdout.splitlines()
        rows = [line.split() for line in listing[1:] if line.split()]
        if not rows: return 'gone'
        stat_col = listing[0].split().index('STAT')
        states = [row[stat_col if i == 0 else 2][0] for i, row in enumerate(rows) if len(row) > (stat_col if i == 0 else 2)]
        if not states: return None
        if struct.unpack('i', fcntl.ioctl(side, termios.FIONREAD, bytes(4)))[0]: return None
        return states if all(state in ('S', 'I', 'Z') for state in states) else None
    def quiet():
        """Reads until the program is idle and says nothing for a while."""
        nonlocal out
        end = time.time() + 20; was = None
        while time.time() < end:
            if select.select([fd], [], [], 0.1)[0]:
                try: part = os.read(fd, 65536)
                except OSError: return
                if not part: return
                out += part; was = None; continue
            now = idle()
            if now is not None and now == was: return
            was = now
    if os.path.isdir('/proc'):
        while open(f'/proc/{pid}/cmdline', 'rb').read() == open('/proc/self/cmdline', 'rb').read(): time.sleep(0.01)
    else:
        time.sleep(0.05)
    quiet()
    for k in keys:
        size(k) if isinstance(k, int) else os.write(fd, k.encode()); quiet()
    quiet()
    done, status = 0, None
    if not os.path.isdir('/proc'):
        end = time.time() + 1
        while time.time() < end:
            done, status = os.waitpid(pid, os.WNOHANG)
            if done: break
            time.sleep(0.01)
    mode = termios.tcgetattr(fd)[3]
    if not done: done, status = os.waitpid(pid, os.WNOHANG)
    if done == 0: os.kill(pid, signal.SIGKILL); os.waitpid(pid, 0); status = 'still runs'
    os.close(side); os.close(fd); return status, out, mode

def differs(job):
    """One session, the program alone and on Node's library: what it says when they differ."""
    name, how, given, alone, node = job
    a, b = how(alone, given), how(node, given)
    return None if a == b else (name, given[:40], a, 'not', b)

def main():
    bad, jobs = 0, []
    with tempfile.TemporaryDirectory() as folder:
        os.chdir(folder)
        for name, small, text in PROGRAMS:
            with open(name + '.js', 'w') as f: f.write(text + '\n')
            subprocess.run([QUENCH, 'aot', name + '.js', name], check=True); both = [os.path.abspath(name)], [QUENCH, name + '.js']
            if (os.path.getsize(name) < 20000000) != small: bad += 1; print(f'{name}: {"not " if small else ""}on the small runtime')
            jobs += [(name, piped, data, *both) for data in PIPED] + [(name, typed, keys, *both) for keys in KEYS.get(name, [])]
        # A session at the terminal mostly waits for its program to fall asleep, so many go side by side.
        with multiprocessing.Pool(16) as pool:
            for said in pool.imap(differs, jobs, 1):
                if said: bad += 1; print(*said)
    print('js readline ok' if bad == 0 else f'js readline: {bad} differ')
    return bad

if __name__ == '__main__':
    sys.exit(main() != 0)
