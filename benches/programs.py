"""Small Lua programs by chance, from what the language has: operations x kinds of values x how they flow. Each has one hot loop, runs as many rounds as
its argument says, and prints all that the loop leaves. Program NUMBER is the same everywhere."""
import random

# Where a value of a kind may come from, besides an operation. Lists have 64 items, and i is the round.
SOURCES = {
    "int": ["a", "b", "i", "k", "p", "up", "o.n", "o.m", "l[i & 63 | 1]", "l[(a & 63) + 1]", "#l", "#s", "one(i)", "mixed(a, i)", "o:get()", "count()", "s:byte(i % #s + 1)", "pair(i, b)",
            "i % 7", "3", "1000"],
    "float": ["x", "y", "o.x", "o.y", "h[i & 63 | 1]", "h[(b & 63) + 1]", "half(x)", "o:len()", "v.x", "1.5", "0.25", "a + 0.5", "i / 3", "z"],
    "string": ["s", "names[i % 4 + 1]", "o.name", '"ab"'],
}
OPERATIONS = {
    "int": ["({i} + {i})", "({i} - {i})", "({i} * {c})", "({i} // {c})", "({i} % {c})", "({i} & {i})", "({i} | {c})", "({i} ~ {i})", "({i} << {c} % 8)", "({i} >> 3)", "math.max({i}, {i})",
            "({b} and {i} or {i})", "-{i}"],
    "float": ["({f} + {f})", "({f} - {f})", "({f} * {f})", "({f} / {c})", "({f} * {i})", "math.sqrt({f} * {f})", "math.abs({f})", "({b} and {f} or {f})", "-{f}", "math.floor({f})"],
    "bool": ["{i} < {i}", "{i} == {i}", "{i} ~= {c}", "{i} % 3 == 0", "{f} < {f}", "{f} >= {f}", "{s} == {s}", "not ({i} <= {i})", "({i} > {c} and {f} > {f})", "({i} < {c} or {i} & 1 == 0)", "flags[i % 5 + 1]"],
}
# What a round may do. The results are kept small: each kind has a way to do that.
STATEMENTS = ["a = {i} & 0xffffff", "b = ({i} + {i}) % 10007", "x = {f} * 0.5", "y = ({f} + {f}) * 0.25 + 1", "a = a + 1", "x = x * 0.999 + {f}", "o.n = {i} & 0xffff", "o.x = {f} * 0.5",
              "l[i & 63 | 1] = {i} & 0xff", "h[i & 63 | 1] = {f} * 0.125", "up = {i} & 1023", "if {b} then\n{S}\nend", "if {b} then\n{S}\nelse\n{S}\nend", "for j = 1, {small} do\n{J}\nend",
              "local t = {{x = {f}, y = {i}}}\nx = x * 0.5 + t.x a = (a + t.y) & 0xffff", "v = v + w x = x * 0.5 + v.x * 1e-9", "local q = {i}\na = (a ~ q) & 0xfffff b = (b + q) % 1009",
              "local g = function(c) return (c + a) & 0xffff end\nb = g({i})", "s = names[({i}) % 4 + 1]", "if #(s .. i) > 9 then b = b + 1 end", "a, b = b, a", "local k2 = 0\nwhile k2 < {small} do k2 = k2 + 1 b = (b + {i}) & 0xfff end",
              "o = objects[i % 2 + 1]"]
IN_LOOP = ["a = (a + l[j] * {c}) & 0xffffff", "x = x * 0.5 + h[j]", "if l[j] > {c} then b = b + 1 end", "l[j] = (l[j] + {c}) & 255", "h[j] = h[j + 1] * 0.5 + 0.25", "b = (b * 31 + j) % 65521", "a = a ~ (j << 2)", "y = y * 0.5 + j"]

PROGRAM = """local rounds = tonumber(arg[1])
local Class = {{}} Class.__index = Class
function Class:get() return self.n + 1 end
function Class:len() return self.x * 0.5 + self.y end
local function new(n) return setmetatable({{n = n, m = n * 2, x = n + 0.5, y = n * 0.25, name = "ab"}}, Class) end
local Vector = {{}}
Vector.__add = function(p, q) return setmetatable({{x = p.x + q.x}}, Vector) end
local l, h, names, flags, objects = {{}}, {{}}, {{"ab", "abc", "b", "xyz"}}, {{true, false, true, true, false}}, {{new(3), new(5)}}
for i = 1, 64 do l[i] = i * 7 % 64 h[i] = i * 0.25 end
local up = 5
local function one(c) return c + 1 end
local function half(c) return c * 0.5 end
local function mixed(c, d) if c > d then return c - d end return d - c end
local function pair(c, d) return c * 2 + d end
local function counter() local n = 0 return function() n = (n + 1) & 255 return n end end
local count = counter()
-- Valgrind can't follow how a fraction is printed: that takes 12 KB below the stack at once.
local function whole(c) c = math.floor(c * 1e6) if c > -1e15 and c < 1e15 then return c end return "large" end
local function hot(rounds, p, z)
  local a, b, k, x, y, s, o = 1, 2, 17, 0.5, 1.5, "abcdefgh", objects[1]
  local sum, total = 0, 0.0        -- so each round counts, not only the last one
  local v, w = setmetatable({{x = 1}}, Vector), setmetatable({{x = 0.5}}, Vector)
  for i = 1, rounds do
{body}
sum = (sum * 3 + a ~ b) & 0xffffff total = total + (x + y)
  end
  return sum, whole(total), a, b, whole(x), whole(y), #s, o.n, whole(o.x), whole(v.x)
end
print(hot(rounds, 11, 2.5))
print(up, l[5], whole(h[5]))
"""


def program(number, seed=1):
    dice = random.Random(f"{seed} {number}")
    left = [9]        # operations that it may still have

    def value(kind):
        left[0] -= 1
        if kind == "bool" or (left[0] > 0 and kind != "string" and dice.random() < 0.55):
            return filled(dice.choice(OPERATIONS[kind]))
        return dice.choice(SOURCES[kind])

    def filled(text):
        for name, make in HOLES.items():
            while "{" + name + "}" in text:
                text = text.replace("{" + name + "}", make(), 1)
        return text.replace("{{", "{").replace("}}", "}")

    HOLES = {"i": lambda: value("int"), "f": lambda: value("float"), "b": lambda: value("bool"), "s": lambda: value("string"), "c": lambda: str(dice.choice([2, 3, 5, 7, 8, 10, 16, 31, 100, 255])),
             "small": lambda: str(dice.choice([3, 8, 15, 60])), "J": lambda: filled(dice.choice(IN_LOOP)), "S": lambda: filled(dice.choice(STATEMENTS[:11]))}
    # The first statement goes through all kinds, so few programs already have each.
    body = [filled(STATEMENTS[number % len(STATEMENTS)])] + [filled(dice.choice(STATEMENTS)) for _ in range(dice.choice([0, 0, 1, 1, 2, 3]))]
    return PROGRAM.format(body="\n".join(body))
