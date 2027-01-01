"""Small Lua programs by chance, from what the language has: an operation on a kind of value, x the way on which its first value comes to it. All these
cells lie in one row by chance, and each round of programs takes the next ones, so that each cell has its turn before one comes again. A program has one
hot loop, runs as many rounds as its argument says, and prints all that the loop leaves. The same seed gives the same programs everywhere."""
import random
import re

CELLS = 3                 # that a program has
# Where a value of a kind may come from, besides an operation, and one that is always there. i is the round.
SOURCES = {
    "int": ["a", "b", "i", "k", "p", "i % 7", "i & 15", "a + 1", "3", "1000"],
    "float": ["x", "z", "i / 3", "a + 0.5", "x * 0.5", "1.5", "0.25"],
    "string": ["s", "names[i % 4 + 1]", "names[b % 4 + 1]", '"ab"'],
    "bool": ["i % 3 == 0", "a > b", "x < z", "flags[i % 5 + 1]"],
    "table": ["lists[i % 3 + 1]", "{i, b}", "{a, 2, 3}", "lists[2]"],
    "function": ["one", "calls[i % 2 + 1]", "function(c) return c + b end"],
    "maybe": ["holes[i % 5 + 1]", "flags[i % 7 + 1]", "nil"],
}
USUAL = {"int": "1", "float": "0.5", "string": '"b"', "bool": "true", "table": "lists[1]", "function": "two", "maybe": "false"}
# What an operation gives, its first value being V: {i}, {f} and {s} are more values of a kind, {c} a constant.
OPERATIONS = {
    "int": {
        "int": ["V + {i}", "V - {i}", "V * {c}", "V // {c}", "V % {c}", "V & {i}", "V | {c}", "V ~ {i}", "V << {c} % 8", "V >> 3", "-V", "~V", "math.max(V, {i})", "math.min(V, {c}, {i})",
                "V // ({i} | 1)", "V % ({i} | 1)", "math.abs(V)", "calls[1](V)"],
        "float": ["math.floor(V * {c})", "math.ceil(V)", "V // 1 | 0"],
        "string": ["#V", "(V:byte(i % 3 + 1) or 0)", "#(V .. i)", "(V:find('b', 1, true) or 7)", "#V:sub(2, {c})", "#V:rep(3)", "#V:upper()", "#V:gsub('a', 'xy')"],
        "table": ["#V", "V[1]", "V[i % 2 + 1]", "sum(V)", "#table.concat(V, ',')", "select('#', table.unpack(V))", "(next(V))", "rawlen(V)", "last(V)"],
        "function": ["V({i})", "V(V({c}))", "select(2, pcall(V, {i}))"],
        "maybe": ["(V and 3 or {i})", "(V == nil and 1 or 2)", "#type(V)"],
    },
    "float": {
        "float": ["V + {f}", "V - {f}", "V * {f}", "V / {c}", "V * {i}", "V // {c}", "V % {c}", "V ^ 2", "-V", "math.sqrt(V * V)", "math.abs(V)", "math.max(V, {f})", "math.sin(V)", "math.fmod(V, {c})"],
        "int": ["V / {c}", "V + 0.5", "V * {f}", "V ^ 2", "math.sqrt(V & 1023)"],
    },
    "bool": {
        "int": ["V < {i}", "V <= {c}", "V == {i}", "V ~= {c}", "V & 1 == 0", "math.type(V) == 'integer'", "V < {f}", "V == {f}"],
        "float": ["V < {f}", "V >= {f}", "V == {f}", "V ~= V"],
        "string": ["V == {s}", "V < {s}", "V ~= 'ab'"],
        "bool": ["not V", "V and {i} < {i}", "V or {i} < {i}", "V == true"],
        "table": ["V == lists[1]", "V[1] == {i}", "V.x == nil"],
        "maybe": ["not V", "V == nil", "V ~= false"],
    },
    "string": {
        "string": ["V .. 'c'", "V:sub(1, 3)", "V .. {s} .. V", "V:lower()"],
        "int": ["'n' .. V % 100", "tostring(V)", "string.char(V % 26 + 97)", "string.format('%d', V)", "names[V % 4 + 1]"],
        "maybe": ["tostring(V)"],
    },
}
# How a value V goes on: what stands in front of the loop (D: a value of its kind), in it, and what is V from there on.
WAYS = {
    "as it is": ("", "", "V"),
    "local": ("", "local t = V", "t"),
    "parallel": ("", "local t, u = V, a a, b = b, a", "t"),
    "field": ("local o = {f = D, g = 1}", "o.f = V o.g = o.g + 1", "o.f"),
    "list": ("local l = {} for j = 1, 64 do l[j] = D end", "l[i & 63 | 1] = V", "l[i + 8 & 63 | 1]"),
    "nested list": ("local m = {} for j = 1, 8 do m[j] = {} for q = 1, 8 do m[j][q] = D end end", "m[i & 7 | 1][i >> 3 & 7 | 1] = V", "m[i & 7 | 1][3]"),
    "map": ("local h = {ab = D, abc = D, b = D, xyz = D}", "h[names[i % 4 + 1]] = V", "h[names[i % 3 + 1]]"),
    "upvalue": ("local up = D local function put(c) up = c end", "put(V)", "up"),
    "argument": ("local function pass(c, d) if d > 2 then return c end return D end", "", "pass(V, i)"),
    "results": ("local function both(c, d) return d, c end", "local _, t = both(V, i)", "t"),
    "recursion": ("local function down(c, n) if n > 0 then return (down(c, n - 1)) end return c end", "", "down(V, i & 3)"),
    "varargs": ("local function rest(_, ...) local t = ... return t, select('#', ...) end", "", "(rest(i, V, a))"),
    "method": ("local C = {} C.__index = C function C:put(c) self.f = c return self end function C:get() return self.f end local m = setmetatable({f = D}, C)", "m:put(V)", "m:get()"),
    "inherited": ("local base = {f = D} local d = setmetatable({g = 1}, {__index = base})", "base.f = V", "d.f"),
    "index function": ("local kept = D local d = setmetatable({}, {__index = function(_, k) return kept end, __newindex = function(_, k, c) kept = c end})", "d.f = V", "d.f"),
    "operator": ("local M = {} M.__add = function(c, d) return setmetatable({f = d.f}, M) end local v = setmetatable({f = D}, M)", "v = v + setmetatable({f = V}, M)", "v.f"),
    "closure": ("", "local c = V local function g() return c end", "g()"),
    "maker": ("local function holder(c) return function(d) local old = c c = d return old end end local g = holder(D)", "", "g(V)"),
    "branch": ("", "local t = D if i % 3 ~= 0 then t = V end", "t"),
    "two ways": ("", "local t if a > b then t = V elseif i % 2 == 0 then t = D else t = V end", "t"),
    "for": ("", "local t = D for j = 1, i & 7 do if j == 3 then break end t = V a = a + j end", "t"),
    "while": ("", "local t, n = D, 0 while n < 12 do n = n + 1 if n & b == 0 then t = V end end", "t"),
    "repeat": ("", "local t, n = 0, i % 5 repeat t = V n = n - 1 until n < 0", "t"),
    "object": ("", "local n = {f = V, g = i}", "n.f"),
    "list of one": ("", "local t for _, c in ipairs({V}) do t = c end", "t"),
    "pairs": ("", "local t for _, c in pairs({f = V}) do t = c end", "t"),
    "insert": ("local q = {}", "table.insert(q, V) if #q > 9 then q = {D} end", "q[#q]"),
    "coroutine": ("local co = coroutine.wrap(function(c) while true do c = coroutine.yield(c) end end)", "", "co(V)"),
    "pcall": ("local function same(c) return c end", "local _, t = pcall(same, V)", "t"),
    "error": ("", "local _, t = pcall(error, {V})", "t[1]"),
    "goto": ("", "local t = V if i % 4 == 0 then goto on end a = a + 1 ::on::", "t"),
}
TAKEN = {"int": "a = (a * 3 + R) & 0xffffff", "float": "y = y * 0.5 + R", "string": "b = b + #R & 1023", "bool": "if R then b = b + 1 & 1023 end"}

NAMED = {          # written in front only if it is used
    "names": 'local names = {"ab", "abc", "b", "xyz"}', "flags": "local flags = {true, false, true, true, false}", "holes": "local holes = {1, false, 3, nil, 5}",
    "one": "local function one(c) return c + 1 end", "two": "local function two(c) return c * 2 end", "calls": "local calls = {function(c) return c - 1 end, function(c) return c ~ 5 end}",
    "lists": "local lists = {{1, 2, 3}, {4, 5}, {6, 7, 8, 9}}", "sum": "local function sum(t) local n = 0 for j = 1, #t do n = n + t[j] end return n end",
    "last": "local function last(t) t[#t + 1] = 5 return table.remove(t) end",
}
PROGRAM = """local rounds = tonumber(arg[1])
{front}
-- Valgrind can't follow how a fraction is printed: that takes 12 KB below the stack at once.
local function whole(c) c = math.floor(c * 1e6) if c > -1e15 and c < 1e15 then return c end return "large" end
local function hot(rounds, p, z)
local a, b, k, x, y, s, total = 1, 2, 17, 0.5, 1.5, "abcdefgh", 0
for i = 1, rounds do
x = a * 0.125
{loop}
total = (total * 3 + a ~ b) & 0xffffff
end
return total, a, b, whole(y)
end
print(hot(rounds, 11, 2.5))
"""

ROW = [(gives, takes, operation, way) for gives, by in OPERATIONS.items() for takes, those in by.items() for operation in those for way in WAYS]
random.Random(0).shuffle(ROW)


def cells(number, seed, count):
    """Those of program NUMBER of the COUNT of a round."""
    first = ((seed - 1) * count + number) * CELLS
    return [ROW[k % len(ROW)] for k in range(first, first + CELLS)]


def program(number, seed=1, count=24):
    dice = random.Random(f"{seed} {number}")

    def value(kind, deep=0.4):
        if kind in ("int", "float") and dice.random() < deep:
            return filled(put(dice.choice(OPERATIONS[kind][kind][:8]), "V", value(kind, 0)))
        return dice.choice(SOURCES[kind])

    def filled(text):
        for hole, make in {"{i}": lambda: value("int"), "{f}": lambda: value("float"), "{s}": lambda: value("string"), "{c}": lambda: str(dice.choice([2, 3, 5, 7, 8, 10, 16, 31, 100, 255]))}.items():
            while hole in text:
                text = text.replace(hole, alone(make()), 1)
        return text

    front, loop = [], []
    for k, (gives, takes, operation, way) in enumerate(cells(number, seed, count)):
        before, goes, comes = WAYS[way]
        for name in set(re.findall(r"local (?:function )?(\w+)", before)):        # each cell has its own
            before, goes, comes = (re.sub(rf"(?<![.\w]){name}\b", f"{name}{k}", text) for text in (before, goes, comes))
        first = value(takes)
        arrives = put(comes, "V", first)
        front.append(put(before, "D", USUAL[takes]))
        loop.append(" ".join(["do", put(put(goes, "D", USUAL[takes]), "V", first), put(TAKEN[gives], "R", filled(put(operation, "V", arrives))), "end"]))
    text = "\n".join(loop + front)
    used, size = set(), -1
    while len(used) > size:
        size = len(used)
        used |= {name for name in NAMED if name in text}
        text += "".join(NAMED[name] for name in used)
    return PROGRAM.format(front="\n".join([NAMED[n] for n in NAMED if n in used] + list(filter(None, front))), loop="\n".join(loop))


def alone(value):
    return value if re.fullmatch(r"[\w.]+", value) else f"({value})"


def put(text, letter, value):
    """VALUE in place of each LETTER that stands alone."""
    return re.sub(rf"(?<![\w.']){letter}(?![\w'])", lambda _: alone(value), text)
