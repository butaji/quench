#!/usr/bin/env python3
"""The V8 v7 program RegExp in C: writes it from bench/v8v7/regexp.js, line by line.

benches/native/make-regexp.py > regexp.c        regexp ROUNDS: once to begin, as the program does, and ROUNDS times more.  -DTRACE prints every result.

Each pattern becomes a function: what it reads in turn, with jumps, and a stack of the places to go back to. Each operation of the program is a line of its block that
makes the same result: where a match and its parts are, the text that a replacement gives, the pieces of a split. A text is bytes; the two letters above 255 that the
program has stand as 0x89 and 0x97, which no pattern tells from them.
"""
import re
import sys
from pathlib import Path

WIDE = {0x2030: 0x89, 0x2014: 0x97}
SPACE = {9, 10, 11, 12, 13, 32, 0xA0}
WORD = {c for c in range(128) if chr(c).isalnum() or c == 95}
DIGIT = set(range(48, 58))
ALL = set(range(256))
DOT = ALL - {10, 13}


def text_of(literal):
    """The bytes of a JavaScript string with its quotes."""
    names = {"n": 10, "t": 9, "r": 13, "b": 8, "f": 12, "v": 11, "0": 0}
    out, i, s = [], 0, literal[1:-1]
    while i < len(s):
        if s[i] != "\\":
            code, i = ord(s[i]), i + 1
        elif s[i + 1] in "ux":
            n = 4 if s[i + 1] == "u" else 2
            code, i = int(s[i + 2:i + 2 + n], 16), i + 2 + n
        else:
            code, i = names.get(s[i + 1], ord(s[i + 1])), i + 2
        out.append(WIDE.get(code, code))
    return bytes(out)


class Pattern:
    """Reads a pattern: ('set', bytes) ('seq', ..) ('or', ..) ('group', n, x) ('many', x, least, most, greedy) ('back', n) ('^',) ('$',) ('b',) ('ahead', x)"""

    def __init__(self, source):
        end = source.rindex("/")
        self.s, self.flags, self.i, self.groups = source[1:end], source[end + 1:], 0, 0
        self.tree = self.choice()
        assert self.i == len(self.s), source

    def peek(self):
        return self.s[self.i:self.i + 1]

    def choice(self):
        ways = [self.row()]
        while self.peek() == "|":
            self.i += 1
            ways.append(self.row())
        return ways[0] if len(ways) == 1 else ("or", *ways)

    def row(self):
        out = []
        while self.peek() not in ("", "|", ")"):
            first = self.groups + 1
            x = self.one()
            if times := re.match(r"\{(\d+)\}", self.s[self.i:]):
                assert x[0] == "set"
                self.i += times.end()
                out += [x] * int(times[1])
                continue
            assert not re.match(r"\{\d+,", self.s[self.i:])
            least, most = {"*": (0, None), "+": (1, None), "?": (0, 1)}.get(self.peek(), (None, None))
            if least is not None:
                self.i += 1
                greedy = self.peek() != "?"
                self.i += not greedy
                x = ("many", x, least, most, greedy, range(first, self.groups + 1))
            out.append(x)
        return ("seq", *out)

    def folded(self, codes):
        codes = {c for c in codes if c < 256}
        if "i" in self.flags:
            codes |= {ord(f(chr(c))) for c in codes if c < 128 for f in (str.upper, str.lower)}
        return frozenset(codes)

    def escape(self):
        c = self.s[self.i + 1]
        self.i += 2
        if c in "dDsSwW":
            codes = {"d": DIGIT, "s": SPACE, "w": WORD}[c.lower()]
            return codes if c.islower() else ALL - codes
        if c in "xu":
            n = 2 if c == "x" else 4
            self.i += n
            return {int(self.s[self.i - n:self.i], 16)}
        return {{"n": 10, "t": 9, "r": 13, "f": 12, "v": 11, "b": 8, "0": 0}.get(c, ord(c))}

    def one(self):
        c = self.peek()
        if c == "(":
            self.i += 1
            ahead, plain = self.s.startswith("?=", self.i), self.s.startswith("?:", self.i)
            self.i += 2 * (ahead or plain)
            if not (ahead or plain):
                self.groups += 1
                n = self.groups
            x = self.choice()
            assert self.peek() == ")"
            self.i += 1
            return ("ahead", x) if ahead else x if plain else ("group", n, x)
        if c == "[":
            self.i += 1
            no = self.peek() == "^"
            self.i += no
            codes = set()
            while self.peek() != "]":
                low = self.item()
                if self.peek() == "-" and self.s[self.i + 1] != "]":
                    self.i += 1
                    high = self.item()
                    if len(low) == len(high) == 1:
                        codes |= set(range(min(low), min(max(high), 255) + 1))
                    else:
                        codes |= low | high | {45}
                else:
                    codes |= low
            self.i += 1
            codes = self.folded(codes)
            return ("set", frozenset(ALL - codes) if no else codes)
        if c == "\\":
            after = self.s[self.i + 1]
            if after == "b":
                self.i += 2
                return ("b",)
            if after in "123456789":
                self.i += 2
                return ("back", int(after))
            return ("set", self.folded(self.escape()))
        self.i += 1
        if c in "^$":
            return (c,)
        return ("set", frozenset(DOT) if c == "." else self.folded({ord(c)}))

    def item(self):
        if self.peek() == "\\":
            return set(self.escape())
        self.i += 1
        return {ord(self.s[self.i - 1])}


def begins(x, rest):
    """The bytes that X with REST behind it may begin with, or None if it may do without one."""
    kind = x[0]
    if kind == "set":
        return x[1]
    if kind == "seq":
        for part in reversed(x[1:]):
            rest = begins(part, rest)
        return rest
    if kind == "or":
        ways = [begins(way, rest) for way in x[1:]]
        return None if None in ways else frozenset().union(*ways)
    if kind == "group":
        return begins(x[2], rest)
    if kind == "many":
        inner = begins(x[1], rest)
        return inner if x[2] else None if None in (inner, rest) else inner | rest
    return rest if kind in "b^" or kind == "ahead" else None


def anchored(x):
    return x[0] == "^" or x[0] == "seq" and len(x) > 1 and anchored(x[1]) or x[0] == "or" and all(map(anchored, x[1:])) or x[0] == "group" and anchored(x[2])


def only_first(x):
    """If one place fails where X could begin, do all behind it fail: X is a letter, whatever follows, and the rest."""
    return x[0] == "seq" and len(x) > 2 and x[1][0] == "set" and x[2][0] == "many" and x[2][1] == ("set", frozenset(ALL)) and x[2][3] is None


def reach(x):
    """The most bytes X can take, or None."""
    kind = x[0]
    if kind == "set":
        return 1
    if kind in ("seq", "or"):
        each = [reach(part) for part in x[1:]]
        return None if None in each else (sum if kind == "seq" else max)(each or [0])
    if kind == "group":
        return reach(x[2])
    if kind == "many":
        return reach(x[1]) if x[3] == 1 else None
    return None if kind == "back" else 0


def needed(x):
    """Letters in a row that every match has, as (the farthest they can be from its start, the letters), or None."""
    far, best, run = 0, None, []
    for part in [*x[1:], ("end",)] if x[0] == "seq" else []:
        if part[0] == "set" and len(part[1]) == 1:
            run += part[1]
            continue
        if len(run) > 1 and (not best or len(run) > len(best[1])):
            best = far, bytes(run)
        more = reach(part) if part[0] != "end" else 0
        if more is None:
            break
        far, run = far + len(run) + more, []
    return best


class Code:
    def __init__(self):
        self.tables, self.functions, self.known = [], [], {}

    def test(self, codes, c):
        """C that says whether byte C is one of CODES."""
        runs, all_codes = [], sorted(codes)
        for code in all_codes:
            if runs and runs[-1][1] == code - 1:
                runs[-1][1] = code
            else:
                runs.append([code, code])
        if runs == [[0, 255]]:
            return "1"
        if len(runs) > 3:
            gaps = ALL - set(codes)
            if len(gaps) <= 3:
                return "(" + " && ".join(f"{c} != {g}" for g in sorted(gaps)) + ")"
            row = ",".join(str(int(i in codes)) for i in range(256))
            if row not in self.tables:
                self.tables.append(row)
            return f"IN[{self.tables.index(row)}][{c}]"
        return "(" + (" || ".join(f"{c} == {a}" if a == b else f"(unsigned)({c} - {a}) <= {b - a}" for a, b in runs) or "0") + ")"

    def pattern(self, source):
        if source not in self.known:
            self.known[source] = name = f"m{len(self.known)}"
            self.functions.append(self.function(name, Pattern(source), source))
        return self.known[source]

    def function(self, name, pattern, source):
        self.lines, self.label, self.returns, self.slots = [], 0, [], 2 * pattern.groups + 2
        out = self.lines
        first = begins(pattern.tree, None)
        self.emit(pattern.tree, None, True)
        body, slots, size = "\n".join("    " + line for line in out), self.slots, 2 * pattern.groups + 2
        if anchored(pattern.tree):
            head, again = "  if (at > 0) return 0;\n", "  return 0;"
        else:
            head, again = "", "  return 0;" if only_first(pattern.tree) else "  if (++at <= n) goto next;\n  return 0;"
        if (far := needed(pattern.tree)) and not head:
            letters = "".join(f"\\{c:03o}" for c in far[1])
            seek = f"  {{ int q = find(s, n, at, \"{letters}\", {len(far[1])}); if (q < 0) return 0; if (at < q - {far[0]}) at = q - {far[0]}; }}\n"
        elif first is not None and len(first) == 1:
            seek = f"  {{ const unsigned char *q = at < n ? memchr(s + at, {min(first)}, (size_t)(n - at)) : 0; if (!q) return 0; at = (int)(q - s); }}\n"
        elif first is not None:
            seek = f"  while (at < n && !{self.test(first, 's[at]')}) at++;\n  if (at >= n) return 0;\n"
        else:
            seek = ""
        back = "".join(f" case {label}: goto L{label};" for label in self.returns)
        stack = f"  Way way[WAYS]; int top = 0;\n" if back or "SET(" in body else ""
        if stack:
            fail = f"fail:\n  while (top) {{\n    Way w = way[--top];\n    if (w.to < 0) {{ c[~w.to] = w.p; continue; }}\n    p = w.p; low = w.low;\n    switch (w.to) {{{back} }}\n  }}\n"
        else:
            fail = "fail:\n" if "goto fail" in body else ""
        low = ", low = 0" if stack else ""
        # A capture that nobody made is -1. The slots behind them say where a round began.
        clear = f"  for (int i = 0; i < {slots}; i++) c[i] = -1;\n"
        comment = source.replace("*/", "* /").replace("/*", "/ *").replace("\\", "\\\\").replace("??", "? ?")
        next_label = "next:" if "next" in again else ""
        return (f"// {comment} .\nstatic int {name}(const unsigned char *s, int n, int at, int *c) {{\n  (void)s; (void)n;\n{head}{stack}  int p{low};\n{next_label}\n{seek}  p = at;\n{clear}"
                f"{body}\n  c[0] = at; c[1] = p;\n  return {size};\n{fail}{'  (void)low;' if low else ''}\n{again}\n}}\n")

    def new(self):
        self.label += 1
        return self.label

    def push(self, label, p, low="0"):
        self.returns.append(label)
        self.lines.append(f"PUSH({label}, {p}, {low});")

    def emit(self, x, rest, last):
        """Code for X. REST: what may come behind it, None for anything; LAST: nothing that can fail comes behind it."""
        kind, out = x[0], self.lines
        if kind == "set":
            out.append(f"if (p >= n || !{self.test(x[1], 's[p]')}) goto fail;")
            out.append("p++;")
        elif kind == "seq":
            parts = x[1:]
            for i, part in enumerate(parts):
                behind = ("seq", *parts[i + 1:])
                self.emit(part, begins(behind, rest), last and i == len(parts) - 1)
        elif kind == "or":
            end = self.new()
            for way in x[1:-1]:
                other = self.new()
                self.push(other, "p")
                self.emit(way, rest, last)
                out.append(f"goto L{end};")
                out.append(f"L{other}:;")
            self.emit(x[-1], rest, last)
            out.append(f"L{end}:;")
        elif kind == "group":
            began = self.slots
            self.slots += 1
            out.append(f"SET({began}, p);")
            self.emit(x[2], rest, False)
            out.append(f"SET({2 * x[1]}, c[{began}]); SET({2 * x[1] + 1}, p);")
        elif kind == "many" and x[1][0] == "set":
            _, (_, codes), least, most, greedy, _ = x
            test = self.test(codes, "s[p]")
            if most == 1:
                if greedy:
                    sure = last or rest is not None and not rest & codes
                    if sure:
                        out.append(f"if (p < n && {test}) p++;")
                    else:
                        other = self.new()
                        out.append(f"if (p < n && {test}) {{")
                        self.push(other, "p")
                        out.append(f"p++; }} L{other}:;")
                else:
                    raise NotImplementedError
            elif greedy:
                again = self.new()
                out.append(f"{{ int from = p; while (p < n && {test}) p++; if (p - from < {least}) goto fail;")
                if last or rest is not None and not rest & codes:
                    out.append("}")
                else:
                    narrow = f"while (p > low && !(p < n && {self.test(rest, 's[p]')})) p--;" if rest is not None else ""
                    out.append(f"low = from + {least}; }}")
                    out.append(f"goto L{again}a; L{again}: p--; L{again}a: {narrow}")
                    out.append("if (p > low)")
                    self.push(again, "p", "low")
            else:
                again, go = self.new(), self.new()
                if least:
                    out.append(f"if (p >= n || !{test}) goto fail;")
                    out.append("p++;")
                out.append(f"goto L{go}; L{again}: if (p >= n || !{test}) goto fail; p++; L{go}:;")
                self.push(again, "p")
        elif kind == "many":
            _, inner, least, most, greedy, groups = x
            assert greedy
            first = begins(inner, rest)
            around = None if None in (first, rest) else first | rest
            if least:
                self.emit(inner, around, False)
            out_of = self.new()
            if most == 1:
                self.push(out_of, "p")
                self.emit(inner, rest, last)
            else:
                loop, began = self.new(), self.slots
                self.slots += 1
                out.append(f"L{loop}:;")
                self.push(out_of, "p")
                out.append(f"SET({began}, p);")
                for g in groups:
                    out.append(f"SET({2 * g}, -1); SET({2 * g + 1}, -1);")
                self.emit(inner, around, False)
                out.append(f"if (p == c[{began}]) goto fail;")
                out.append(f"goto L{loop};")
            out.append(f"L{out_of}:;")
        elif kind == "ahead":
            assert x[1][0] == "seq" and len(x[1]) == 2 and x[1][1][0] == "set"
            out.append(f"if (p >= n || !{self.test(x[1][1][1], 's[p]')}) goto fail;")
        elif kind == "back":
            out.append(f"if (c[{2 * x[1]}] >= 0) {{ int k = c[{2 * x[1] + 1}] - c[{2 * x[1]}]; if (k > n - p || memcmp(s + p, s + c[{2 * x[1]}], (size_t)k)) goto fail; p += k; }}")
        elif kind == "^":
            out.append("if (p) goto fail;")
        elif kind == "$":
            out.append("if (p != n) goto fail;")
        elif kind == "b":
            word = self.test(WORD, "s[p]"), self.test(WORD, "s[p - 1]")
            out.append(f"if ((p < n && {word[0]}) == (p && {word[1]})) goto fail;")
        else:
            raise NotImplementedError(x)


HEAD = r"""// Written by benches/native/make-regexp.py from bench/v8v7/regexp.js.
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct { int n; const unsigned char *at; } Text;
typedef struct { int to, p, low; } Way;
typedef int Match(const unsigned char *s, int n, int at, int *c);     // gives how many places it filled: where the match and its groups begin and end
enum { WAYS = 1 << 16, PLACES = 64 };
#define PUSH(l, a, b) do { if (top == WAYS) abort(); way[top++] = (Way){l, a, b}; } while (0)
#define SET(i, v) do { PUSH(~(i), c[i], 0); c[i] = (v); } while (0)
#define TEXT(s) (Text){sizeof s - 1, (const unsigned char *)s}

static uint32_t seed = 49734321;
static uint32_t random28(void) {
  seed = (seed + 0x7ed55d16) + (seed << 12);
  seed = (seed ^ 0xc761c23c) ^ (seed >> 19);
  seed = (seed + 0x165667b1) + (seed << 5);
  seed = (seed + 0xd3a2646c) ^ (seed << 9);
  seed = (seed + 0xfd7046c5) + (seed << 3);
  seed = (seed ^ 0xb55a4f09) ^ (seed >> 16);
  return seed & 0xfffffff;
}

// The text and N - 1 others that differ from it in one letter.
static Text *variants(Text t, int n) {
  Text *all = malloc(sizeof *all * (size_t)n);
  unsigned char *to = malloc((size_t)t.n * (size_t)n);
  all[0] = t;
  for (int i = 1; i < n; i++, to += t.n) {
    int at = (int)((uint64_t)random28() * (uint64_t)t.n >> 28), c = t.at[at];
    memcpy(to, t.at, (size_t)t.n);
    to[at] = (unsigned char)((c == 0x89 ? 0x2030 : c == 0x97 ? 0x2014 : c) + (int)(random28() >> 21)) & 127;
    all[i] = (Text){t.n, to};
  }
  return all;
}

// Where the K letters begin in S from AT on, or -1.
static inline int find(const unsigned char *s, int n, int at, const char *letters, int k) {
  while (at <= n - k) {
    const unsigned char *q = memchr(s + at, letters[0], (size_t)(n - k + 1 - at));
    if (!q) return -1;
    at = (int)(q - s);
    if (q[1] == letters[1] && !memcmp(q, letters, (size_t)k)) return at;
    at++;
  }
  return -1;
}

// RESULTS are made in full: everything that is here may be looked at.
static int places[PLACES];
static unsigned char made[1 << 20];
static Text pieces[1 << 12];
static int count;
#define SEEN() __asm__ volatile("" ::: "memory")
#ifdef TRACE
static void show(const unsigned char *s, int n) { printf("<"); for (int i = 0; i < n; i++) printf("%02x", s[i]); printf(">"); }
#define TRACED(x) x
#else
#define TRACED(x)
#endif

static void exec(Match *m, Text t, int *last) {
  int from = last ? *last : 0;
  count = from > t.n ? 0 : m(t.at, t.n, from, places);
  if (last) *last = count ? places[1] : 0;
  TRACED(if (!count) printf("null"); else printf("%d", places[0]); for (int i = 0; i < count; i += 2) if (places[i] < 0) printf("-"); else show(t.at + places[i], places[i + 1] - places[i]); puts("");)
  SEEN();
}

static void replace(Match *m, Text t, Text by, int *last) {
  int from = 0, at = 0, n = 0, c[PLACES];
  if (last) *last = 0;
  while (at <= t.n && m(t.at, t.n, at, c)) {
    memcpy(made + n, t.at + from, (size_t)(c[0] - from));
    n += c[0] - from;
    memcpy(made + n, by.at, (size_t)by.n);
    n += by.n;
    from = c[1];
    at = c[1] + (c[1] == c[0]);
    if (!last) break;
  }
  memcpy(made + n, t.at + from, (size_t)(t.n - from));
  count = n + t.n - from;
  TRACED(show(made, count); puts("");)
  SEEN();
}

static void split(Match *m, Text t) {
  int from = 0, at = 0, c[PLACES], k;
  count = 0;
  while (at < t.n && (k = m(t.at, t.n, at, c)) && c[0] < t.n) {
    if (c[1] == c[0] && c[1] == from) { at++; continue; }
    pieces[count++] = (Text){c[0] - from, t.at + from};
    for (int i = 2; i < k; i += 2) pieces[count++] = c[i] < 0 ? (Text){0, 0} : (Text){c[i + 1] - c[i], t.at + c[i]};
    at = from = c[1];
  }
  pieces[count++] = (Text){t.n - from, t.at + from};
  TRACED(for (int i = 0; i < count; i++) show(pieces[i].at, pieces[i].n); puts("");)
  SEEN();
}

static void match_all(Match *m, Text t) {
  int at = 0, c[PLACES];
  count = 0;
  while (at <= t.n && m(t.at, t.n, at, c)) {
    pieces[count++] = (Text){c[1] - c[0], t.at + c[0]};
    at = c[1] + (c[1] == c[0]);
  }
  TRACED(if (!count) printf("null"); for (int i = 0; i < count; i++) show(pieces[i].at, pieces[i].n); puts("");)
  SEEN();
}
"""

STRING = r"'(?:[^'\\]|\\.)*'|\"(?:[^\"\\]|\\.)*\""
LITERAL = r"/(?:[^/\\\[]|\\.|\[(?:[^\]\\]|\\.)*\])+/[gimy]*"


def main():
    program = (Path(__file__).resolve().parents[2] / "bench/v8v7/regexp.js").read_text()
    lines = program[program.index("function RegExpBenchmark() {"):program.index("  function run() {")].splitlines()[1:]
    code, outside, setup, blocks, named, texts, block = Code(), [], [], [], {}, {}, None

    def text(word, index):
        if index:
            return f"{word}[i]"
        if word[0] in "'\"":
            value = text_of(word)
            if value not in texts:
                texts[value] = f"T{len(texts)}"
                shown = "".join(chr(c) if 32 <= c < 127 and c not in b'"\\?' else f"\\{c:03o}" for c in value)
                outside.append(f'static const char {texts[value]}[] = "{shown}";')
            return f"TEXT({texts[value]})"
        return word

    def pattern(word):
        source = named.get(word, word)
        name = code.pattern(source)
        # Where the next exec of a pattern with g begins belongs to the pattern; a literal is a new one each time.
        return name, f"&{word}_last" if word in named and "g" in Pattern(source).flags else "&(int){0}" if "g" in Pattern(source).flags else "0"

    for line in lines:
        line = line.strip()
        if not line or line.startswith("//"):
            continue
        if found := re.fullmatch(rf"var (re\d+) = ({LITERAL});", line):
            named[found[1]] = found[2]
            outside.append(f"static int {found[1]}_last __attribute__((unused));")
        elif found := re.fullmatch(rf"var (\w+) = ({STRING});", line):
            outside.append(f"#define {found[1]} {text(found[2], 0)}")
        elif found := re.fullmatch(rf"var (\w+) = computeInputVariants\(({STRING}|\w+), ?(\d+)\);", line):
            outside.append(f"static Text *{found[1]};")
            setup.append(f"  {found[1]} = variants({text(found[2], 0)}, {found[3]});")
        elif found := re.fullmatch(r"function (runBlock\d+)\(\) \{", line):
            block = [f"static void {found[1]}(void) {{"]
            blocks.append((found[1], block))
        elif re.fullmatch(r"for \(var i = \d+; i < \d+; i\+\+\) \{", line):
            block.append("  " + line.replace("var", "int"))
        elif line == "}":
            block.append("  }" if sum(l.count("{") - l.count("}") for l in block if "for" in l or l == "  }") > 0 else "}")
        elif found := re.fullmatch(rf"({LITERAL}|re\d+)\.exec\(({STRING}|\w+)(\[i\])?\);", line):
            name, last = pattern(found[1])
            block.append(f"  exec({name}, {text(found[2], found[3])}, {last});")
        elif found := re.fullmatch(rf"({STRING}|\w+)(\[i\])?\.(replace|split|match)\(({LITERAL}|re\d+)(?:, ({STRING}))?\);", line):
            name, last = pattern(found[4])
            what = text(found[1], found[2])
            if found[3] == "replace":
                assert "$" not in found[5]
                block.append(f"  replace({name}, {what}, {text(found[5], 0)}, {last});")
            elif found[3] == "split":
                block.append(f"  split({name}, {what});")
            else:
                assert last != "0"
                block.append(f"  match_all({name}, {what});")
        else:
            sys.exit(f"not understood: {line[:200]}")
    print(HEAD)
    print("static const unsigned char IN[][256] = {\n" + ",\n".join("{" + row + "}" for row in code.tables) + "};\n")
    print("\n".join(code.functions))
    print("\n".join(outside))
    for _, block in blocks:
        print("\n".join(block))
    print("\nstatic void begin(void) {\n" + "\n".join(setup) + "\n}")
    print("static void run(void) {\n  for (int i = 0; i < 5; i++) {\n" + "\n".join(f"    {name}();" for name, _ in blocks) + "\n  }\n}")
    print("""
int main(int argc, char **argv) {
  int rounds = argc > 1 ? atoi(argv[1]) : 1;
  if (!rounds) return 0;
  begin();
  for (int i = 0; i <= rounds; i++) run();
  puts("RegExp 1");
  return 0;
}""")


main()
