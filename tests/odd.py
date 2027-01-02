#!/usr/bin/env python3
"""Random JavaScript programs, each without JIT, by default and finished, and by Node where there is one: all have to print the same.

tests/odd.py [--quench FILE] [--node FILE] [--seed N] [--programs N] [--seconds N] [--keep FOLDER] [FILE ...]

A program is a tree of statements, made from its number alone, so a number is enough to have it again. One that fails is cut down: what can go without
that it stops failing goes. What is known to be missing is left out: null and undefined are one value, no holes in array literals.
A finished program rounds no sum of a long whole number and a short one before it is done: a seed that adds that way far beyond 2^53 differs.
FILE: run these instead and cut down what fails, line by line.
"""
import argparse, os, random, signal, subprocess, sys, tempfile, time
from concurrent.futures import ThreadPoolExecutor

EDGES = ["0", "-0", "1", "-1", "2", "7", "255", "4095", "65535", "2147483647", "-2147483648", "4294967295", "268435455", "536870912", "1073741824",
         "9007199254740991", "140737488355327", "-140737488355328", "0.5", "-0.5", "0.1", "1.5", "1e21", "1e-7", "3.25", "NaN", "Infinity"]
NUMBERS = ["+", "-", "*", "/", "%", "&", "|", "^", "<<", ">>", ">>>"]
TESTS = ["<", ">", "<=", ">=", "==", "!=", "===", "!=="]


class Maker:
    def __init__(self, seed):
        self.r, self.depth, self.names, self.functions = random.Random(seed), 0, [], []

    def pick(self, *ways):
        return self.r.choice(ways)

    def number(self):
        r = self.r.random()
        return self.r.choice(EDGES) if r < .25 else str(self.r.randrange(-20, 100)) if r < .9 else "%.2f" % self.r.uniform(-9, 9)

    def value(self, deep=0):
        """An expression that gives a number, mostly; a text or nothing at all at times."""
        r = self.r.random()
        if deep > 2 or r < .15: return self.number()
        if r < .45: return self.r.choice(["a", "b", "c", "i", "o.x", "o.y", "p.x", "p.z", "s"])
        if r < .52: return "l[%s]" % self.index()
        if r < .56: return "l.length"
        if r < .60: return "o.m(%s)" % self.value(deep + 1)
        if r < .66 and self.functions: return "%s(%s, %s)" % (self.r.choice(self.functions), self.value(deep + 1), self.value(deep + 1))
        if r < .69: return "Math.%s(%s)" % (self.pick("floor", "abs", "sqrt", "ceil"), self.value(deep + 1))
        if r < .71: return "Math.%s(%s, %s)" % (self.pick("max", "min"), self.value(deep + 1), self.value(deep + 1))
        if r < .74: return "(%s ? %s : %s)" % (self.test(deep + 1), self.value(deep + 1), self.value(deep + 1))
        if r < .76: return "(-%s)" % self.pick("a", "b", "o.x")
        if r < .77: return "(~%s)" % self.value(deep + 1)
        if r < .78: return "(%s %s %s)" % (self.value(deep + 1), self.pick("&&", "||"), self.value(deep + 1))
        return "(%s %s %s)" % (self.value(deep + 1), self.r.choice(NUMBERS[:4] if self.r.random() < .6 else NUMBERS), self.value(deep + 1))

    def index(self):
        return self.pick("i % 8", "i & 3", "0", "1", "l.length - 1", "(i * 3) % 11", "a & 7", "l.length", "i")

    def test(self, deep=0):
        r = self.r.random()
        if r < .1: return self.value(deep)
        if r < .2: return "%s %s undefined" % (self.pick("o.y", "p.z", "l[%s]" % self.index(), "o.n"), self.pick("===", "!=="))
        if r < .25: return "!" + self.pick("a", "o.y", "p.z", "s", "l[2]")
        if r < .3: return "typeof %s === \"%s\"" % (self.pick("a", "o.y", "p.z", "s", "l[1]"), self.pick("number", "string", "undefined"))
        if r < .5: return "i %% %d === %d" % (self.r.randrange(2, 9), self.r.randrange(2))
        return "%s %s %s" % (self.value(deep), self.r.choice(TESTS), self.value(deep))

    def statement(self, room):
        r = self.r.random()
        v = self.value
        if room > 0 and r < .12: return ("if (%s) {" % self.test(), self.block(room - 1), "}")
        if room > 0 and r < .17: return ("if (%s) {" % self.test(), self.block(room - 1), "} else {", self.block(room - 1), "}")
        if room > 1 and r < .22:
            self.depth += 1
            return ("for (var j%d = 0; j%d < %d; j%d++) {" % (self.depth, self.depth, self.r.randrange(1, 6), self.depth), self.block(room - 2), "}")
        if r < .45: return "%s %s %s;" % (self.pick("a", "b", "c"), self.pick("=", "=", "+=", "-=", "*="), v())
        if r < .58: return "%s = %s;" % (self.pick("o.x", "o.y", "p.x", "p.z", "o.n"), v())
        if r < .64: return "l[%s] = %s;" % (self.pick("i % 8", "i & 3", "l.length", "0"), v())
        if r < .70: return "if (l.length < 40) l.push(%s);" % v()
        if r < .74: return "%s = l.pop();" % self.pick("a", "o.y", "p.z")
        if r < .76: return "%s = l.shift();" % self.pick("b", "o.x")
        if r < .78: return "l.length = %s;" % self.pick("0", "2", "l.length >> 1", "5")
        if r < .80: return "if (l.length > 3) l.splice(%d, %d);" % (self.r.randrange(3), self.r.randrange(3))
        if r < .84: return "o = new %s(%s, %s);" % (self.pick("A", "B"), v(), v())
        if r < .86: return "p = {x: %s%s};" % (v(), self.pick("", ", z: " + v(), ", y: 1"))
        if r < .88: return "p = o;"
        if r < .91: return "s = %s;" % self.pick('"k" + i', 's + "x"', 'String(a)', '""', '"" + (i & 3)', 's.length > 20 ? "" : s + i')
        if r < .94: return "%s%s;" % (self.pick("a", "b", "o.x", "count"), self.pick("++", "--"))
        if r < .97: return "g = function (q) { return q %s %s; };" % (self.r.choice(NUMBERS[:4]), self.pick("a", "i", "o.x", "2"))
        return "b = g(%s);" % v()

    def block(self, room):
        return [self.statement(room) for _ in range(self.r.randrange(1, 4))]

    def program(self):
        out = [("function A(x, y) {", ["this.x = x;", "this.y = y;"], "}"), ("function B(x, y) {", ["this.y = y;", "this.x = x;", "this.n = 0;"], "}"),
               "A.prototype.m = function (q) { return q %s this.x; };" % self.r.choice(NUMBERS[:4]),
               "B.prototype.m = function (q) { return %s; };" % self.pick("this.y", "this.n++", "q", "this.x - q"),
               "var a = %s, b = %s, c = %s, s = \"\", count = 0, i = 0;" % (self.number(), self.number(), self.number()),
               "var l = [%s], o = new A(%s, %s), p = {x: %s};" % (", ".join(self.number() for _ in range(self.r.randrange(5))), self.number(), self.number(), self.number()),
               "var g = function (q) { return q; };"]
        for k in range(self.r.randrange(3)):
            body = self.pick("return %s;" % self.value(1), None)
            lines = [body] if body else self.block(1) + ["return %s;" % self.value(1)]
            out.append(("function f%d(q, w) {" % k, [x.replace("i ", "q ") if isinstance(x, str) else x for x in lines], "}"))
            self.functions.append("f%d" % k)
        rounds = self.pick(1, 5, 60, 600, 3000)
        body = [self.statement(2) for _ in range(self.r.randrange(2, 9))]
        out.append(("function run(rounds) {", [("for (i = 0; i < rounds; i++) {", body + ["if (i %% %d === 0) show();" % max(1, rounds // 8)], "}")], "}"))
        out.append(("function show() {", ["console.log(a, b, c, s, count, l.length, l[0], l[1], l[l.length - 1], o.x, o.y, o.n, p.x, p.z);"], "}"))
        out += ["run(%d);" % rounds, "show();", "console.log(l.join());"]
        return out


def text(tree, deep=0):
    lines = []
    for x in tree:
        if isinstance(x, str): lines.append("  " * deep + x)
        else:
            for part in x: lines += text(part, deep + 1) if isinstance(part, list) else ["  " * deep + part]
    return lines


def smaller(tree):
    """Each tree that lacks one statement, and each that has what stands in one in its place."""
    for k in range(len(tree) - 1, -1, -1):
        yield tree[:k] + tree[k + 1:]
        x = tree[k]
        if not isinstance(x, str):
            for n, part in enumerate(x):
                if isinstance(part, list):
                    if not x[0].startswith("function"): yield tree[:k] + part + tree[k + 1:]
                    for q in smaller(part):
                        yield tree[:k] + [x[:n] + (q,) + x[n + 1:]] + tree[k + 1:]


def answers(options, source):
    with tempfile.TemporaryDirectory() as at:
        file, out = at + "/odd.js", {}
        with open(file, "w") as f: f.write(source)

        def run(name, command):
            # Its own work counts, not how busy the machine is.
            try: p = subprocess.run(["sh", "-c", 'ulimit -t 8; exec "$@"', "sh", *command], capture_output=True, timeout=55)
            except subprocess.TimeoutExpired: out[name] = "no end"; return
            if -p.returncode in (signal.SIGXCPU, signal.SIGKILL): out[name] = "no end"; return
            out[name] = "ended by %d" % -p.returncode if p.returncode < 0 else "failed" if p.returncode else p.stdout.decode(errors="replace")

        if options.node: run("node", [options.node, file])
        run("no-jit", [options.quench, "--no-jit", file])
        run("default", [options.quench, file])
        run("aot", [options.quench, "aot", file, at + "/odd"])
        if out["aot"] == "": run("aot", [at + "/odd"])
        return out


def fails(options, source):
    out = answers(options, source)
    first = out.get("node", out["no-jit"])
    if first in ("failed", "no end"): return ""      # no program
    return " ".join(k for k, v in out.items() if v != first)


def cut(options, tree, why):
    """While it still fails in one of the same ways."""
    end, again = time.time() + 40, True
    while again and time.time() < end:
        again = False
        for t in smaller(tree):
            if time.time() > end: break
            now = fails(options, "\n".join(text(t)) + "\n")
            if set(now.split()) & set(why.split()):
                tree, again = t, True
                break
    return tree


def main():
    o = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    o.add_argument("--quench", default="target/quench"); o.add_argument("--node", default=""); o.add_argument("--seed", type=int, default=1)
    o.add_argument("--programs", type=int, default=10**6); o.add_argument("--seconds", type=float, default=30); o.add_argument("--most", type=int, default=3); o.add_argument("--keep", default=""); o.add_argument("files", nargs="*")
    options = o.parse_args()
    options.quench = os.path.abspath(options.quench)
    end, bad, done = time.time() + options.seconds, [], 0
    trees = (open(f).read().splitlines() for f in options.files) if options.files else (Maker(n).program() for n in range(options.seed, options.seed + options.programs))

    def one(job):
        n, tree = job
        return n, tree, fails(options, "\n".join(text(tree)) + "\n")

    jobs = enumerate(trees, options.seed)
    with ThreadPoolExecutor(4) as pool:
        while time.time() < end and len(bad) < options.most:
            some = [x for _, x in zip(range(16), jobs)]
            if not some: break
            for n, tree, why in pool.map(one, some):
                done += 1
                if why: bad.append((n, tree, why))
        bad = bad[:options.most]
        for (n, tree, why), t in zip(bad, pool.map(lambda b: cut(options, b[1], b[2]), bad)):
            source = "\n".join(text(t)) + "\n"
            print("== %d differs: %s\n%s" % (n, why, source))
            for k, v in answers(options, source).items(): print("%-8s %s" % (k, v[-300:].strip().replace("\n", " / ")))
            if options.keep: open(os.path.join(options.keep, "odd-%d.js" % n), "w").write(source)
    print("%d programs, %d differ" % (done, len(bad)))
    sys.exit(1 if bad else 0)


if __name__ == "__main__":
    main()
