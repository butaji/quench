#!/usr/bin/env python3
"""Programs from the definition of Lua, for who judges a build. Nobody writes them down: a new word, rule or function of the library brings new ones by itself.

benches/probes.py QUENCH FOLDER N      writes N of them there, and says what they cover

- FORMS: each way to read a statement and an expression by the rules of qc/lua/grammar.qc, with the signs of LUA-WORDS and the functions of LUA-LIBRARY.
- KINDS: what each form takes and gives is asked of the definition (--no-jit), once for all kinds of values in each hole; so programs are made that go on.
- WAYS: how a value comes to where it is asked for. They are the reasons for a lost fact that mix tells (benches/lacks.py), and the known one.
- Each program is about little, so that what it is about decides what it costs: a few statements in a loop, which take two kinds and integers, at one of the PLACES.
  Assignments, signs and reading are in each, and of the other sorts of statements and expressions one. What was used least comes first, form by form and, for each hole of it, way by way.
- SIZES: how often a known loop goes round, and how much a table or block holds: where one of mix's limits is asked from both sides.
What a program prints without machine code is what it has to print in the other modes.
"""
import itertools
import random
import re
import subprocess
import sys
from collections import Counter
from pathlib import Path
from tempfile import TemporaryDirectory

LANGUAGE = Path(__file__).resolve().parent.parent / "qc/lua"
WORD = re.compile(r""";[^\n]*|("[^"]*"|'.'|\(|\)|[^\s()"]+)""")
LEXEMES = {'"<name>"', '"<number>"', '"<string>"', '"<eof>"'}
# What a rule does with a name that it reads, and so what stands there. A rule that does something else with one fails here until it has its line.
NAMES = {"new-local": "new", "new-parameter": "new", "count-round": "new", "variable": "value", "member-of": "field", "method-of": "method", "field-named": "field",
         "goes-to": "label", "label-placed": "label", "attribute": "attribute"}
HOLES = {"lua:expression": "E", "lua:block": "B", "lua:round": "B", "lua:statements": "B", "lua:register": "COUNT", "lua:behind-label": ""}
OUTSIDE = {"os", "io", "package", "debug"}      # what these give depends on more than the program
LITERALS = {"integer": ["3", "1", "0", "7", "-5", "255", "4294967296", "9007199254740993", "math.maxinteger"], "float": ["0.5", "2.0", "-1.25", "1e300", "0.0"],
            "numeral": ["'12'", "'0.5'"], "string": ["'a'", "'bcd'", "''", "'some longer text'"], "pattern": ["'%d'", "'%s'", "'%a+'"], "boolean": ["true", "false"], "nil": ["nil"],
            "list": ["{3, 1, 2}", "{0.5, 2, 'a'}", "{1, 2, 3, 4, 5, 6, 7, 8, 9}"], "record": ["{x = 1, y = 0.5, m = function() return 2 end}", "{y = 2.5, x = 4, z = 'a', m = function() return 1 end}"],
            "object": ["setmetatable({x = 1, y = 2}, META)"], "function": ["function() return 1 end", "function(a) return 2 end", "math.type"]}
SIZES = [2, 3, 4, 5, 8, 16, 40]
AGAIN = 0.5             # how often a value is one that is there already: a fact is worth something only where it is asked for again
MANY = [1, 2, 4, 8]     # statements in a block, half as many in one within it
MOST_TRIED = 200         # kinds tried for one form
MOST_LOADED = 10000      # texts in one run: a program has room for 39000 functions
# Another way, asked of a value of KIND with the texts A and B for it: what stands in front of the loop, at the begin of a round, and for the value.
WAYS = {
    "known": lambda v, a, b: ("", "", a),
    "memory": lambda v, a, b: (f"local {v} = held({{x = {a}, y = {b}}})", "", f"{v}.x"),
    "element": lambda v, a, b: (f"local {v} = held({{{', '.join((a, b) * (SIZES[-1] // 2))}}})", "", f"{v}[{{round}}]"),
    "ways met": lambda v, a, b: ("", f"local {v} if i % 3 == 0 then {v} = {a} else {v} = {b} end", v),
    "system": lambda v, a, b: (f"local {v} if n % 2 == 0 then {v} = {a} else {v} = {b} end", "", v),
    "call": lambda v, a, b: (f"local function {v}(k) if k > 0 then return {v}(k - 1) end return {a} end", "", f"{v}(i % 2)"),
    "caller": lambda v, a, b: ((v, a, b), "", v),
    "kept word": lambda v, a, b: ("", f"local {v} = {{x = {a}}} if i % 4 == 0 then {v}.x = {b} end", f"{v}.x"),
    "loop": lambda v, a, b: (f"local {v}, {v}_ = {a}, {b}", f"{v}, {v}_ = {v}_, {v}", v)}
# Where the statements stand, as often as M says.
PLACES = {"once": "{body}", "known loop": "for {a} = 1, {m} do\n{body}\nend", "known loops": "for {a} = 1, {m} do\nfor {b} = {a} + 1, {m} do\n{body}\nend\nend",
          "counted loop": "for {a} = 1, n % 3 + {m} + 5 do\n{body}\nend",
          "loop that adds": "for {a} = 1, {m} do\nlocal {b} = {a}\nwhile {b} <= {m} do\n{body}\n{b} = {b} + 1\nend\nend", "call": "local function {a}_({a})\n{body}\nend\n{a}_(1)\n{a}_(i)"}
# What it does there with the element of a list V that a loop made: a place where a value goes through memory is asked for each.
ACCESS = ("", "{v}[{r}] = {x}", "last = {v}[{r}]")
# ROUNDS DEPTH are its arguments. Valgrind maps the stack only where its pointer has been, and our code writes below that: so each program goes down there first.
HEAD = """local n = tonumber((...)) or 9
local function deep(n) if n > 0 then return 3 - deep(n - 1) end return 0 end
if deep(tonumber((select(2, ...))) or 0) == 1 then error() end
local META = {METHODS}
local kept = {}
local function held(t) kept[#kept % 4 + 1] = t return t end
"""
KIND = """local function kind(...)
  local v = ...
  local t = type(v)
  if t == "function" and select("#", ...) == 3 then return "iteration" end
  if t == "table" then return getmetatable(v) and "object" or #v > 0 and "list" or "record" end
  return math.type(v) or t == "string" and (v:find("%%") and "pattern" or tonumber(v) and "numeral") or t
end
"""
SAY = """local function say(...)
  for i = 1, select("#", ...) do
    local v = select(i, ...)
    local t = type(v)
    local first = t == "table" and (rawget(v, "x") or rawget(v, 1))
    print(t, t == "table" and rawlen(v) or (t == "function" or t == "thread") or v, type(first) ~= "table" and math.type(first))
  end
end
"""


def terms(text):
    """What a text in QC says: lists of lists and words."""
    stack = [[]]
    for word in filter(None, WORD.findall(text)):
        if word == "(":
            stack.append([])
        elif word == ")":
            stack[-2].append(stack.pop())
        else:
            stack[-1].append(word)
    return stack[0]


def listed(name, file):
    return next(t for t in terms((LANGUAGE / file).read_text()) if len(t) > 1 and t[1] == [name])[2:]


class Grammar:
    """Each way to read a rule, as words and holes: E an expression, B a block, P what an assignment or a call names, or what stands for a name."""

    def __init__(self, holes):
        self.rules = {t[1][0]: (t[1][1:], t[2:]) for t in terms((LANGUAGE / "grammar.qc").read_text()) if t[0] == "rule"}
        self.holes = HOLES | holes

    def name_use(self, name, body):
        """What the rule does later with the name that it has read."""
        for part in body:
            if isinstance(part, list) and part:
                if name in part[1:] and part[0] in NAMES:
                    return NAMES[part[0]]
                names, inner = self.rules.get(part[0], ((), ())) if isinstance(part[0], str) and name in part[1:] else ((), ())
                if found := self.name_use(name, part) or (names and self.name_use(names[part.index(name) - 1], inner)):
                    return found

    def ways(self, part, body, above):
        if isinstance(part, str):
            return [(part[1:-1],)] if part[0] == '"' and part not in LEXEMES else [()]
        head = part[0]
        if isinstance(head, list):
            return self.row(part, body, above)
        if head == "or":
            ways = [w for way in part[1:] for w in self.row(way, body, above)]
            return ways + [()] * (isinstance(part[-1][0], str) or part[-1][0][0] == "sees")     # where none fits nothing is read
        if head == "maybe":
            return [(), *self.row(part[1:], body, above)]
        if head in ("unexpected", "no-parameter", "no-for"):
            return []
        if head in ("sees", "when", "if"):
            return [()]
        if head == "=":
            return [(self.name_use(part[1], body),)] if part[2] == '"<name>"' else self.ways(part[2], body, above)
        if head == "function-read":
            return self.of(part[1], above)
        if head == "any":
            return [("SIGN",)]
        if head == "closes":
            return [(part[1][1:-1],)]
        if head in self.holes:
            return [(self.holes[head],)]
        if head in self.rules:
            names = [(self.name_use(self.rules[head][0][i], self.rules[head][1]),) for i, a in enumerate(part[1:]) if a == '"<name>"']
            return [(*sum(names, ()), *w) for w in self.of(head, above)]
        if '"<name>"' in part:
            return [(NAMES[head],)]
        if '"<number>"' in part or '"<string>"' in part:
            return [("TEXT",)]
        return [("LOOP",) * (head in ("loop-begins", "each-begins")) + w for w in self.row(part[1:], body, above)]

    def row(self, parts, body, above):
        ways = [self.ways(p, body, above) for p in parts]
        for i, part in enumerate(parts[1:], 1):
            if part == ["any"] and parts[i - 1][0] == "sees":
                ways[i] = [(parts[i - 1][1][1:-1],)]
        return [sum(w, ()) for w in itertools.product(*ways)]

    def of(self, rule, above=()):
        """A rule within itself comes only once more."""
        body = self.rules[rule][1]
        return [] if above.count(rule) > 1 else list(dict.fromkeys(tuple(filter(None, w)) for w in self.row(body, body, (*above, rule))))


def forms():
    """The expressions, what an assignment or a call may name, and the statements."""
    signs = [w[0][1:-1] for w in listed("LUA-WORDS", "grammar.qc") if isinstance(w, list)]
    library = {part[0].strip('"'): [f[0][1:-1] for f in part[1:]] for part in listed("LUA-LIBRARY", "lib.qc")}
    grammar = Grammar({"lua:table": "TABLE"})
    places = grammar.of("lua:suffixed")
    methods = [m for m in library["string"]] + ["m"]
    called = [tuple(m if w == "method" else w for w in p) for p in places for m in (methods if "method" in p else [0])]
    given = [f if part == "R-GLOBALS" else f"{part}.{f}" for part, fs in library.items() if part not in OUTSIDE and not part.startswith("R-F") for f in fs if f not in ("dump", "collectgarbage", "random", "randomseed", "print", "warn", "clock", "time")]
    expressions = [w for w in grammar.of("lua:prefix") if w not in places and w != ("...",) and w != ("TEXT",)] + Grammar({}).of("lua:table") + called
    expressions += [("E", s, "E") for s in signs] + [(f, "(", *("E , " * n)[:-3].split(), ")") for f in given for n in range(4)]
    return list(dict.fromkeys(expressions)), [p for p in places if p[-1] in ("value", "field", "]")], Grammar({"lua:suffixed": "P"}).of("lua:statement")


def asked(quench, tries):
    """What kind the definition gives for each text, or None where it is an error."""
    head = (HEAD + KIND).replace("{METHODS}", methods()).replace("\nlocal ", "\n") + "local function try(f) local function done(ok, ...) io.write(ok and kind(...) or '-', '\\n') end done(pcall(f)) end\n"
    def some(k):
        with TemporaryDirectory() as folder:
            file = Path(folder, "kinds.lua")
            file.write_text(head + "".join(f"try(load[==[{t}]==])\n" for t in tries[k:k + MOST_LOADED]))
            done = subprocess.run([quench, "--no-jit", file], capture_output=True, text=True, timeout=60)
        return done.stdout.splitlines() if not done.returncode else sys.exit(done.stderr[-300:])
    return [None if kind == "-" else kind for k in range(0, len(tries), MOST_LOADED) for kind in some(k)]


def methods():
    names = {m for f in LANGUAGE.glob("*.qc") for m in re.findall(r'"__([a-z]+)"', f.read_text())} - {"gc", "mode", "close", "name", "metatable", "prog", "pairs", "tostring"}
    return "{" + ", ".join(f"__{m} = function(a, b) return 1 end" for m in sorted(names)) + "}"


class Table:
    """What each form takes and gives. GIVES: kind -> [(form, kinds of its holes)]. DONE: the statements that go on, with the kinds they take."""

    def __init__(self, quench):
        rng, (expressions, places, statements) = random.Random(1), forms()
        places = [p for p in places if p[0] == "value"]
        self.samples, self.gives, self.does = {k: v[0] for k, v in LITERALS.items()}, {}, []
        calls = [e for e in expressions if e[-1] in (")", "TEXT", "TABLE") and e[0] not in ("-", "#", "~", "not", "(", "E", "function")]
        full = []
        for s in statements:
            if s == ("P",):
                full += calls
            elif "label" not in s and s not in ((";",), ("break",)):
                for put in itertools.product(places, repeat=s.count("P")):
                    put = iter(put)
                    row = sum((next(put) if w == "P" else (w,) for w in s), ())
                    full += [tuple(a if w == "attribute" else w for w in row) for a in (("const", "close") if "attribute" in row else ("",))]
        known = 0
        while known < len(self.samples):        # a kind that came up is given to all
            known, self.gives = len(self.samples), {}
            self.tried(quench, rng, expressions, lambda t: f"return {t}", lambda f, kinds, got: self.gives.setdefault(got, []).append((f, kinds)))
        self.tried(quench, rng, full, lambda t: f"{t} return 1", lambda f, kinds, got: self.does.append((f, kinds)))

    def tried(self, quench, rng, forms, said, keep):
        jobs = []
        for form in forms:
            open_ones = [w for w in form if w in ("E", "value")]
            combos = list(itertools.product(self.samples, repeat=len(open_ones)))
            for kinds in rng.sample(combos, min(len(combos), MOST_TRIED)):
                front, text = self.sample(form, kinds)
                jobs.append((form, kinds, front + said(text)))
        for (form, kinds, text), got in zip(jobs, asked(quench, [j[2] for j in jobs])):
            if got:
                if got not in self.samples and got != "iteration":
                    self.samples[got] = f"(function() {text} end)()"
                keep(form, kinds, got)

    def sample(self, form, kinds):
        kinds, front, out, n = iter(kinds), "", [], 0
        for w in form:
            n += 1
            if w == "value":
                front += f"local v{n} = {self.samples[next(kinds)]} "
            out.append({"value": f"v{n}", "E": "", "field": "x", "new": f"w{n}", "COUNT": "1", "LOOP": "", "TABLE": "{1}", "TEXT": "'12'", "B": "do local z = {} if #kept > 9 then error() end kept[#kept + 1] = z end"}.get(w, w)
                       or (self.samples[next(kinds)] if w == "E" else ""))
        return front, " ".join(out)


def group(form):
    """Ways to say the same count as one."""
    return "library" if form[1:2] == ("(",) and form[0] not in ("value", "function") or ":" in form and "m" not in form else form


class Program:
    """A loop around a few statements. USED counts what the programs so far have: forms, their kinds, and how each of their holes got its value."""

    def __init__(self, table, seed, used):
        self.table, self.rng, self.used = table, random.Random(seed), used
        open_ones = {k for g in table.gives.values() for f, kinds in g if sort(f) == "read" for k in kinds[:1]}
        self.kinds = {"integer", *self.least([(k, j) for k in sorted(open_ones) for j in table.samples if k != j], lambda pair: (pair, *pair))}
        self.sorts = {"=", "local", "sign", "read", "name", *(self.least(sorted({sort(f) for f, _ in of}), lambda s: ((s, "sort"),)) for of in (table.does, sum(table.gives.values(), [])))}
        self.names, self.front, self.begin, self.end, self.given, self.shown = 0, [], [], [], [], ["sum", "last"]
        a, b = self.name("r"), self.name("r")
        place, many, access = self.least(itertools.product(PLACES, SIZES, ACCESS), lambda p: ((*p, "place"), *zip(p, ("place", "size", "access"))))
        self.scope = [{"i": "integer"} | {v: "round" for v, hole in ((a, "{a}"), (b, "{b}")) if hole in PLACES[place]}]
        body = self.block(0) + self.end
        if access:
            v, kind, at = self.name(), self.rng.choice(sorted(self.kinds)), ["i % 16 + 1", *(r for r, k in self.scope[0].items() if k == "round")][-1]
            self.front.append(f"local {v} = {{}} for k = 1, {SIZES[-1]} do {v}[k] = {self.literal(kind)} end")
            self.shown.append(f"{v}[2]")
            body.append(access.format(v=v, r=at, x=self.literal(kind)))
        body = [PLACES[place].format(a=a, b=b, m=many, body="\n".join(body))]
        names = [g[0] for g in self.given]
        lines = [HEAD.replace("{METHODS}", methods()) + SAY, *self.front, "local sum, last = 0", f"local function piece({', '.join(names)})", "local i = 0", "while i < n do i = i + 1", *self.begin, *body, "end",
                 "return i", "end", "local ok, error"]
        lines += [f"ok, error = pcall({', '.join(['piece', *(g[k] for g in self.given)])}) say(ok, error)" for k in ((1, 2) if names else (1,))]
        self.text = "\n".join([*filter(None, lines), f"say({', '.join(self.shown)})", ""])

    def name(self, letter="v"):
        self.names += 1
        return f"{letter}{self.names}"

    def least(self, what, key):
        """The one that was used least: by how it counts as a whole, then by each part."""
        what = list(what)
        best = min((tuple(self.used[k] for k in key(w)), self.rng.random(), i) for i, w in enumerate(what))
        for k in key(what[best[2]]):
            self.used[k] += 1
        return what[best[2]]

    def literal(self, kind):
        return self.rng.choice(LITERALS.get(kind) or [self.table.samples[kind]])

    def value(self, kind, deep, where, also=None):
        """A text for a value of KIND: one that a form gives, a variable, or a literal that comes here one of the WAYS."""
        near = [v for s in self.scope for v, k in s.items() if k == kind or (k, kind) == ("round", "integer")]
        if near and self.rng.random() < AGAIN:
            return self.rng.choice(near[-4:])
        gives = [g for g in self.table.gives.get(kind, ()) if self.kinds.issuperset(g[1]) and sort(g[0]) in self.sorts]
        if kind == "iteration" or gives and self.rng.random() < 0.6 - 0.25 * deep:
            form, kinds = self.least(gives or self.table.gives[kind], lambda g: (group(g[0]), g[0][0] if g[0][1:2] == ("(",) else g[0][2:4], g[0], g))
            return self.filled(form, kinds, deep + 1)[0]
        way = self.least(WAYS, lambda w: ((where, w), (kind, w)))
        counting = [v for s in self.scope for v, k in s.items() if k == "round"]
        v = self.name()
        front, begin, text = WAYS[way](v, self.literal(kind), self.literal(also or kind))
        text = text.replace("{round}", self.least(("", " - 1", " + 1"), lambda s: ((s, "index"),)).join((counting[-1], "")) if counting else "i % 16 + 1")
        if way == "caller":
            self.given.append(front)
        else:
            self.front += [front]
            if kind == "integer" and way in ("element", "memory"):      # what holds it is a value as well
                self.scope[0][v] = "list" if way == "element" else "record"
        if way == "loop":
            self.end.append(begin)
            self.shown.append(v)
        else:
            self.begin.append(begin)
        return text

    def filled(self, form, kinds, deep):
        """The text of a form, and its statements in front."""
        kinds, out, loop, new, inside = iter(kinds), [], False, [], form[0] == "function" or form[:2] == ("local", "function")
        for at, w in enumerate(form):
            if w in ("E", "value"):
                kind = next(kinds)
                text = self.value(kind, deep, (form, at))
                if w == "value" and not text.isidentifier():
                    v = self.name()
                    self.before.append(f"local {v} = {text}")
                    text, self.scope[-1][v] = v, kind
                out.append(text)
            elif w == "B":
                self.scope.append({v: "round" if "COUNT" in form else "integer" for v in new})
                body = self.block(deep + 1, loop)
                out += ["\n", "\n".join(body + [f"return {self.value('integer', 1, (form, at))}"] * inside), "\n"]
                self.scope.pop()
            elif w == "new":
                new.append(self.name())
                out.append(new[-1])
            elif w == "LOOP":
                loop = self.name("g")
                self.before.append(f"local {loop} = 0")
            else:
                out.append({"field": "x", "TABLE": "{1, 2}", "TEXT": "'12'"}.get(w) or (self.count(form, at) if w == "COUNT" else w))
        return " ".join(out), new

    def count(self, form, at):
        """From, to, or the step of a loop that counts."""
        nth = form[:at].count("COUNT")
        near = [v for s in self.scope[-1:] for v, k in s.items() if k in ("integer", "round") and len(self.scope) > 1]
        many = self.rng.choice(SIZES)
        return self.least([["1", "i % 3", *[f"{v} + 1" for v in near[:1]]], [str(many), f"n % {many}", "#{1, 2, 3}"], ["1", "2", "3"]][nth], lambda w: (("count", nth, w.strip("0123456789")),))

    def block(self, deep, loop=None):
        lines, held = [], self.before if deep else None
        if loop:
            lines.append(f"{loop} = {loop} + 1 if {loop} > {self.rng.choice(SIZES)} then break end")
        self.scope.append({})
        for _ in range(max(1, self.rng.choice(MANY) >> deep)):
            self.before = []
            form, kinds = self.least([d for d in self.table.does if (self.kinds.issuperset(d[1]) or d[1] == ("iteration",)) and sort(d[0]) in self.sorts if deep < 2 or "B" not in d[0]], lambda d: (said(d[0]), d[0], d))
            text, new = self.filled(form, kinds, deep)
            lines += [*self.before, text]
            if form[0] == "local" and form[1] != "function":
                given = [k for w, k in zip([w for w in form if w in ("E", "value")], kinds)]
                for v, kind in itertools.zip_longest(new, given[:len(new)], fillvalue="nil"):
                    self.scope[-1][v] = kind
        for v, kind in self.scope.pop().items():
            if kind == "iteration":
                continue
            lines.append(f"sum = sum + {v}" if kind in ("integer", "float", "round") else f"last = {v}")
        self.before = held
        return lines


def said(form):
    """What counts as one statement: all calls are, and all that differ only in what they assign to."""
    return tuple(w for w in form if w not in ("value", "field", "[", "]", ".")) if "=" in form else ("call",) if "B" not in form and form[0] != "local" else form


def sort(form):
    """What a statement or an expression is, roughly."""
    first, rest = form[0], form[1:]
    if first in ("local", "if", "while", "for", "repeat", "function", "do", "goto"):
        return first
    if "=" in form and first != "{":
        return "="
    if group(form) == "library" and form[-1] == ")":
        return "library"
    if first == "{" or form == ("TABLE",):
        return "table"
    if form[-1] in (")", "TEXT", "TABLE") and form != ("(", "E", ")"):
        return "call"
    return "read" if form[-1] in ("field", "]") else "sign" if first in ("-", "#", "~", "not") or len(form) == 3 and form[1] not in ("E", ".") else "name"


def made(quench, folder, many):
    """Writes so many programs there, and gives how often each thing was used, and the table of what there is. One that ends with an error stays only where nothing else came of ten tries."""
    table, used, seed = Table(quench), Counter(), 0
    for k in range(many):
        file = folder / f"p{k:03}.lua"
        for _ in range(10):
            seed, now = seed + 1, used.copy()
            file.write_text(Program(table, seed, now).text)
            try:
                done = subprocess.run([quench, "--no-jit", file.name, "100", "0"], cwd=folder, capture_output=True, text=True, timeout=2, errors="replace")
            except subprocess.TimeoutExpired:
                continue
            if not done.returncode and "boolean\tfalse" not in done.stdout[:14]:
                break
        used = now
    return used, table


if __name__ == "__main__":
    used, table = made(Path(sys.argv[1]).resolve(), Path(sys.argv[2]), int(sys.argv[3]))
    for what, all_of in ("statements", table.does), ("expressions", [g for of in table.gives.values() for g in of]):
        for part, those in ("", {f for f, _ in all_of}), (" with the kinds of their holes", set(all_of)):
            print(f"{sum(used[t] > 0 for t in those)} of {len(those)} {what}{part}")
    holes, kinds = ({k[0] for k in used if len(k) == 2 and k[1] in WAYS and isinstance(k[0], shape)} for shape in (tuple, str))
    print(f"{sum(used[h, w] > 0 for h in holes for w in WAYS)} of {len(holes) * len(WAYS)} ways to the {len(holes)} holes that were filled,",
          f"{sum(used[k, w] > 0 for k in kinds for w in WAYS)} of {len(kinds) * len(WAYS)} ways of the {len(kinds)} kinds")
