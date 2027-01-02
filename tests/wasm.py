#!/usr/bin/env python3
"""The official WebAssembly tests: wasm.py SUITE WASM-TOOLS RUNNER [-N | -aot] [NAME ..]
SUITE is a checkout of github.com/WebAssembly/testsuite, RUNNER what tests/wasm.qc became. Prints what does something else than it should."""
import concurrent.futures, json, os, re, struct, subprocess, sys, tempfile
suite, tools, runner, *names = sys.argv[1:]
heat = [names.pop(0)[1:]] if names and names[0][0] == "-" else []     # machine code from the N-th call or round on, or -aot; without it --no-jit
ahead = heat == ["aot"]
suite, runner = os.path.abspath(suite), os.path.abspath(runner)
names = names or sorted(f[:-5] for f in os.listdir(suite) if f.endswith(".wast"))
WHAT = {1: "threw", 2: "gave a value, not", 3: "threw something else than", 4: "no such export"}
SPECTEST = '''(module
  (global (export "global_i32") i32 (i32.const 666)) (global (export "global_i64") i64 (i64.const 666))
  (global (export "global_f32") f32 (f32.const 666.6)) (global (export "global_f64") f64 (f64.const 666.6))
  (table (export "table") 10 20 funcref) (table (export "table64") i64 10 20 funcref) (memory (export "memory") 1 2) (memory (export "shared_memory") 1 2 shared)
  (func (export "print")) (func (export "print_i32") (param i32)) (func (export "print_i64") (param i64)) (func (export "print_f32") (param f32))
  (func (export "print_f64") (param f64)) (func (export "print_i32_f32") (param i32 f32)) (func (export "print_f64_f64") (param f64 f64)))'''

def word(n): return struct.pack("<Q", n & (1 << 64) - 1)
def text(s):
    b = s.encode("utf-8", "surrogatepass")
    return word(len(b)) + b + bytes(-len(b) % 8)
LANES = {"i8": 8, "i16": 16, "i32": 32, "i64": 64, "f32": 32, "f64": 64}
def words(v):
    """A value as (how it is compared, word) pairs."""
    kind, x = v["type"], v.get("value")
    if kind == "v128":
        size, lane = LANES[v["lane_type"]], v["lane_type"]
        if lane == "f32":
            how, bits = [], []
            for y in x:
                how.append({"nan:canonical": 2, "nan:arithmetic": 3}.get(y, 1)); bits.append(0 if y.startswith("nan") else int(y) & 0xffffffff)
            return [(how[i] | how[i + 1] << 4 | 256, bits[i] | bits[i + 1] << 32) for i in (0, 2)]
        if lane == "f64":
            return [({"nan:canonical": 3, "nan:arithmetic": 4}.get(y, 0), 0 if y.startswith("nan") else int(y)) for y in x]
        whole = sum((int(y) & (1 << size) - 1) << size * i for i, y in enumerate(x))
        return [(0, whole & (1 << 64) - 1), (0, whole >> 64)]
    if kind in ("i32", "f32", "i64", "f64"):
        if x in ("nan:canonical", "nan:arithmetic"): return [((1 if kind == "f32" else 3) + (x == "nan:arithmetic"), 0)]
        return [(0, int(x) & (1 << int(kind[1:])) - 1)]
    if x == "null" or "null" in kind: return [(0, 0)]
    if x is None: return [(5, 0)]
    return [(0, (0xfffe << 48) + int(x))] if kind in ("externref", "anyref", "hostref") else [(5, 0)]
def expected(results):
    ways = [[]]
    for r in results:
        ways = [w + words(o) for w in ways for o in (r["values"] if r["type"] == "either" else [r])]
    return word(2) + word(len(ways[0])) + word(len(ways)) + b"".join(word(h) + word(x) for w in ways for h, x in w)

def run(name):
    with tempfile.TemporaryDirectory() as at:
        made = subprocess.run([tools, "json-from-wast", f"{suite}/{name}.wast", "-o", f"{at}/s.json", "--wasm-dir", at], capture_output=True, text=True)
        if made.returncode: return name, 0, ["wasm-tools: " + made.stderr.strip().splitlines()[-1]]
        open(f"{at}/spectest.wat", "w").write(SPECTEST)
        subprocess.run([tools, "parse", f"{at}/spectest.wat", "-o", f"{at}/spectest.wasm"], check=True)
        out, lines, index, count, left = [], [], {}, 0, []
        def say(line, *parts): out.append(b"".join(parts)); lines.append(line)
        def module(path, outcome, line):
            nonlocal count
            say(line, word(1), text(f"{at}/{path}"), outcome); count += 1
        module("spectest.wasm", word(0), 0); say(0, word(2), word(0), text("spectest"))
        bytes_of = {}
        for c in json.load(open(f"{at}/s.json"))["commands"]:
            kind, line = c["type"], c["line"]
            path = c.get("binary_filename") or c.get("filename")
            def act(a, outcome):
                k = index.get(a.get("module"), index.get(None))
                if a["type"] == "invoke":
                    args = [x for v in a["args"] for _, x in words(v)]
                    say(line, word(3), word(k), text(a["field"]), word(len(args)), *map(word, args), outcome)
                else: say(line, word(4), word(k), text(a["field"]), outcome)
            if kind == "module":
                index[None] = count
                if c.get("name"): index[c["name"]] = count
                module(path, word(0), line)
            elif kind == "module_definition": bytes_of[c.get("name")] = bytes_of[None] = path
            elif kind == "module_instance":
                index[None] = count
                if c.get("instance"): index[c["instance"]] = count
                module(bytes_of[c.get("module")], word(0), line)
            elif kind == "register": say(line, word(2), word(index.get(c.get("name"), index.get(None))), text(c["as"]))
            elif kind == "action": act(c["action"], word(0))
            elif kind == "assert_return": act(c["action"], expected(c["expected"]))
            elif kind in ("assert_trap", "assert_exhaustion"): act(c["action"], word(1) + text(c["text"]))
            elif kind == "assert_exception": act(c["action"], word(1) + text("uncaught exception"))
            elif kind in ("assert_invalid", "assert_malformed", "assert_unlinkable", "assert_uninstantiable"):
                if c.get("module_type") == "text": left.append(line)     # texts that are no module: only bytes come to us
                else: module(path, word(1) + text("" if kind in ("assert_invalid", "assert_malformed") else c["text"]), line)
            else: return name, 0, [f"{line}: unknown command {kind}"]
        open(f"{at}/script", "wb").write(b"".join(out) + word(0))
        try:
            ran = subprocess.run([runner, f"{at}/script", *([f"{at}/ahead"] if ahead else heat)], capture_output=True, timeout=10)
            if ahead and not ran.returncode: ran = subprocess.run([f"{at}/ahead"], capture_output=True, timeout=10)
        except subprocess.TimeoutExpired: return name, len(lines), ["more than a minute"]
        wrong, p, d = [], 0, ran.stdout
        while p + 24 <= len(d):
            i, what, got = struct.unpack_from("<QQq", d, p); p += 24
            if what in (1, 3) and got < 0: got, p = d[p:p - got].decode("latin1"), p - got
            wrong.append(f"{lines[i]}: {WHAT.get(what, 'word %d of the result is' % (what - 100))} {got if isinstance(got, str) else hex(got & (1 << 64) - 1)}")
        if ran.returncode: wrong.append(f"ended with {ran.returncode} {ran.stderr.decode()[-200:]}")
        return name, len(lines), wrong
with concurrent.futures.ThreadPoolExecutor(os.cpu_count()) as pool: results = list(pool.map(run, names))
bad = [r for r in results if r[2]]
for name, count, wrong in bad:
    print(f"{name}: {len(wrong)} of {count} wrong")
    for w in wrong[:8 if len(bad) < 12 else 2]: print("   ", w)
print(f"{len(results) - len(bad)} of {len(results)} files right, {sum(r[1] for r in results)} commands, {sum(len(r[2]) for r in bad)} wrong")
sys.exit(bool(bad))
