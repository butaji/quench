-- What went wrong once in Lua programs, and loops that get hot in every way a loop can end. Says nothing when all is right.
do
    local t = {[""] = 1, ["and"] = 2}
    assert(t[""] == 1 and t[string.sub("abc", 3, 2)] == 1)
    assert(t["and"] == 2 and t["a\110d"] == 2)
end
do
    local function split(x) return x // 65536, x % 65536 end
    for i = -16, 16 do
        local q, r = split(i * 65536 - 1)
        assert(q == i - 1 and r == 65535)
    end
end
local a, b
a = 1
local function counter() local n, m n = 2 m = n return function() n = n + 1 return n, m end end
local n, m = counter()()
assert(a == 1 and b == nil and n == 3 and m == 2 and _G.a == nil and _G.n == nil)

-- The right side can capture its own target. A loop can write again after a capture.
local function captures()
  local f, x, read
  f = function() return f end
  for i = 1, 3 do x = i if i == 1 then read = function() return x end end end
  assert(f() == f and read() == 3)
end
captures()

-- Initializers still see outer bindings, including through a nested function.
do
  local x = 7
  do
    local x, get = x + 1, function() return x end
    assert(x == 8 and get() == 7)
    local function once(n, last) if not last then return n end end
    local seen
    for x in once, x do seen = x end
    assert(seen == 8)
  end
  assert(x == 7)
end

local function returns(n) local i = 0 while true do i = i + 1 if i > n then return i end end end
local function breaks(n)
  local i, s = 0, 0
  while i < n do i = i + 1 if i % 4001 == 0 then break end for j = 1, 3 do s = s + j end end
  return i, s
end
-- Each exit belongs to its own loop, including exits before and after a nested loop.
for stop = 1, 3 do
  local x = 0
  while true do
    if stop == 1 then break end
    repeat x = x + 1 if stop == 2 then break end x = x + 1 until true
    if x == 2 then break end
    assert(x == 1)
    break
  end
  assert(x == stop - 1)
end
local function walks(t) local c = 0 while t do c = c + 1 t = t.next end return c end
local function repeats(n) local a = n repeat local b = a a = a - 1 if b == 5 then return b, a end until a < 0 return "end" end
local list
for i = 1, 3000 do list = {next = list} end
for r = 1, 4 do
  assert(returns(5000) == 5001 and walks(list) == 3000 and repeats(2) == "end")
  local i, s = breaks(10000)
  local x, y = repeats(3000)
  assert(i == 4001 and s == 24000 and x == 5 and y == 4)
end

-- Messages as lua5.4 has them (the position in front is not compared)
local function ends(m, want) return m and m:sub(-#want) == want end
local function fails(src, want)
  local f, m = load(src)
  if f then local ok, e = pcall(f) return not ok and ends(e, want) end
  return ends(m, want)
end
-- Nonprinting source bytes must never alias the tokens for a name or a keyword.
assert(not load("local \001a=1") and not load("local a\140z=2"))
assert(load("return '\001\140'")() == "\001\140")
assert(2^3^2 == 512 and -2^2 == -4 and 2^-2 == 0.25)
local function by3(x) return x * 3 end
local function by127(x) return x * 127 end
local function byneg128(x) return x * -128 end
local function by129(x) return x * 129 end
assert(by3(3) == 9 and by127(-7) == -889 and byneg128(11) == -1408 and by129(11) == 1419)
local function shifted(x) return x << 1 end
local function shifted2(x) return x << 2 end
assert(shifted(-73) == -146 and shifted2(-73) == -292)
local x, y, z = load("return ~0, ~5, ~2.0")()
assert(x == -1 and y == -6 and z == -3 and ~setmetatable({}, {__bnot = function() return "bn" end}) == "bn")
assert(fails("return ~3.5", "number has no integer representation") and fails("return ~{}", "bitwise operation on a table value"))
assert(fails("return 1//0", "attempt to divide by zero") and fails("return 1%0", "attempt to perform 'n%0'"))
assert(fails("return 'a' + 1", "attempt to add a 'string' with a 'number'") and fails("for i = 'a', 3 do end", "(number expected, got string)"))
assert(fails("local a <const> = 5 return function() a = 6 end", "attempt to assign to const variable 'a'"))
assert(fails("local a <foo> = 5", "unknown attribute 'foo'") and fails("(a) = 1", "syntax error near '='"))
assert(fails("return math.floor(nil)", "(number expected, got nil)") and fails("return ('a'):rep(nil)", "(number expected, got nil)"))
-- What the operand at fault is called follows from the rows in front of it
for src, name in pairs{["return math.huge << 1"] = "number (field 'huge') has no integer representation", ["return 1 + none"] = "a nil value (global 'none')",
  ["return 'a' .. none"] = "(global 'none')", ["return 'a' .. {}"] = "a table value", ["local t = {} return #t.x"] = "(field 'x')", ["local t, i = {}, 1 return -t[i]"] = "(field '?')",
  ["return none.x.y"] = "(global 'none')", ["local t = {} t.x.y = 1"] = "(field 'x')", ["local t = {} return t.x[1]"] = "(field 'x')", ["none()"] = "(global 'none')",
  ["local t = {} local r = t.x(1, 2, 3, 4, 5, 6) return r"] = "(field 'x')", ["local t = {} return t:x()"] = "(method 'x')", ["none(...)"] = "(global 'none')",
  ["none(math.max(1))"] = "(global 'none')", ["return ('x')()"] = "a string value (constant 'x')", ["local t = {} return (t.x or t.y) + 1"] = "a nil value",
  ["local t = {} if t.x then return 1 end return t.x + 1"] = "(field 'x')", ["return pcall(nil) or error(select(2, pcall(nil)), 0)"] = "attempt to call a nil value",
  ["local function f(t) return t.x.y end for i = 1, 20000 do f{x = {}} end f{}"] = "(field 'x')", ["local function f(t) return t.x + 1 end for i = 1, 20000 do f{x = i} end f{}"] = "(field 'x')"} do
  assert(fails(src, name), src)
end
assert(fails("return 1 2", "<eof> expected near '2'") and fails("break", "break outside loop at line 1"))
-- Delimiters at every byte in a word, including an escaped quote and a partial close.
for i = 0, 8 do
  local x = string.rep("x", i)
  assert(load("return [=[\r\n" .. x .. "]!\n\ry]=]")() == x .. "]!\ny")
  assert(load("--" .. x .. "\rreturn 'a" .. x .. "\\'b'")() == "a" .. x .. "'b")
end
assert(load([[return "\a\b\f\n\r\t\v\\\"\'\x41\066\u{43}"]])() == string.char(7,8,12,10,13,9,11,92,34,39,65,66,67))
assert(fails("return 'abc\\", "unfinished string near <eof>") and fails("return 'abc\\x", "hexadecimal digit expected near ''abc\\x'"))
assert(fails("--[[ x", "unfinished long comment (starting at line 1) near <eof>") and fails("return 'abc", "unfinished string near <eof>"))

-- goto: on, back, out of loops that are hot, with new locals each round
local function walk(n)
  local total, i = 0, 0
  ::again::
  i = i + 1
  for j = 1, i do if j * i > n then goto out end total = total + 1 end
  if i < 1500 then goto again end
  do return -1 end
  ::out::
  return total * 100 + i
end
local function skips(n) local s = 0 for i = 1, n do if i % 3 == 0 then goto on end s = s + i ::on:: end return s end
local fs = {}
do local i = 1 ::l:: local x = i fs[i] = function() return x end i = i + 1 if i <= 3 then goto l end end
assert(walk(50) == 3408 and walk(100000) == 5040417 and skips(3000) == 3000000 and fs[1]() == 1 and fs[3]() == 3)
-- Sibling labels share a name. A nested jump skips both sibling blocks.
do
  local n = 0
  do goto skip ::skip:: n = n + 1 end
  do if n == 1 then goto done end ::skip:: n = n + 2 end
  ::done:: assert(n == 1)
end
-- over a variable that is to be closed, to the end of the block
do
  local closed = 0
  local function once(skip) for i = 1, 3 do if skip[i] then goto next end local x <close> = setmetatable({}, {__close = function() closed = closed + i end}) ::next:: end return closed end
  assert(once({true, false, true}) == 2 and once({}) == 8)
end
-- a list that lies in its table, written through another name of that table: what was read of it before is over
do
  for round = 1, 2 do
    local piles = {}
    local function push(disk, pile) local top = piles disk.next = top piles[pile] = disk end
    local function pop(pile) return piles[pile] end
    push({}, 1)
    push(pop(1), 2)
    assert(piles[1] == piles[2] and piles[1].next == piles)
  end
end
-- a disk that one way takes from the pile that another put it on: the two are one object
do
  local function play(rounds)
    local piles, moved = {}, 0
    local function push(disk, pile) local top = piles[pile] if top and disk.size >= top.size then error('too big') end disk.next = top piles[pile] = disk end
    local function pop(pile) local top = piles[pile] piles[pile] = top.next top.next = nil return top end
    local function move(n, from, to)
      if n == 1 then push(pop(from), to) moved = moved + 1 return end
      local other = 6 - from - to
      move(n - 1, from, other) push(pop(from), to) moved = moved + 1 move(n - 1, other, to)
    end
    for at = 4, 1, -1 do push({size = at}, 1) end
    move(rounds, 1, 2)
    return moved
  end
  for round = 1, 3 do assert(play(3) == 7) end
end
-- goto into the round of another one
local function rounds(m)
  local s, n = "", 0
  if m == 1 then goto b elseif m == 2 then goto c end
  ::a:: s = s .. "a" n = n + 1
  ::b:: s = s .. "b" n = n + 1
  if n < 5 then goto a end
  ::c:: s = s .. "c" n = n + 1
  if n < 9 then goto b end
  return s
end
assert(rounds(0) == "abababcbc" and rounds(1) == "bababcbcbc" and rounds(2) == "cbababcbc")
assert(fails("goto x", "no visible label 'x' for <goto> at line 1") and fails("::a:: ::a::", "label 'a' already defined on line 1"))
assert(fails("goto x\ngoto x\nlocal a ::x:: return a", "<goto x> at line 1 jumps into the scope of local 'a'"))
assert(fails("::x:: local function f() goto x end", "no visible label 'x' for <goto> at line 1"))
assert(fails("do goto x end local a ::x:: return a", "<goto x> at line 1 jumps into the scope of local 'a'"))

-- <close>: the last one first, out of loops, returns, gotos and errors; an error while closing takes the place of the one before
local seq = 0
local function mark(d, bad) return setmetatable({}, {__close = function(o, e) seq = seq * 10 + d if bad then error("new", 0) end end}) end
local function closes(n)
  local a <close> = mark(1)
  for i = 1, n do local b <close> = mark(2) if i == 2 then break end end
  do local d <close> = mark(4) goto on end
  ::on::
  local c <close> = mark(3)
  return n
end
assert(closes(5) == 5 and seq == 22431)
assert(fails("local a <close>, b, c <close> = nil", "multiple to-be-closed variables in local list"))
local function each(how)
  for i in function(s, c) if c < 3 then return c + 1 end end, nil, 0, mark(5) do
    if how == i then break elseif how == i + 10 then return i elseif how == i + 20 then error("x") end
  end
  seq = seq * 10 + 6
end
seq = 0 each(0) each(2) each(12) pcall(each, 22)
assert(seq == 565655)
seq = 0
local ok, e = pcall(function() local a <close> = mark(4, true) local b <close> = mark(5, true) error("first", 0) end)
assert(not ok and e == "new" and seq == 54 and fails("local t <close> = 3", "variable 't' got a non-closable value"))

-- A named write can widen its slot before a comparison against a constant.
do
  local function negative(t, x) t.x = x if t.x < 0 then return true end return false end
  local t = {x = 1}
  for i = 1, 32 do assert(not negative(t, i)) end
  assert(negative(t, -0.5) and t.x == -0.5)
  assert(negative(t, setmetatable({}, {__lt = function() return true end})))
  assert(not negative(t, 0))
end

-- A field update can reuse its receiver only when both operands name it.
do
  local function add(t) t.x = t.x + t.y end
  local t, u = {x = 1, y = 2}, {x = 3, y = 7}
  add(t)
  t.x = t.x + u.y
  assert(t.x == 10 and u.x == 3)
  local writes = {}
  local y = setmetatable({}, {__add = function(x) t.x = nil return x + 1 end})
  t = setmetatable({x = 5, y = y}, {__newindex = writes})
  add(t)
  assert(writes.x == 6 and t.x == nil)
end

-- An existing false value still bypasses __newindex. Deletion restores it.
do
  local writes = {}
  local t = setmetatable({x = false, false}, {__newindex = writes})
  t.x, t[1] = 7, 8
  assert(t.x == 7 and t[1] == 8 and writes.x == nil and writes[1] == nil)
  t.x, t[1] = nil, nil
  t.x, t[1] = 9, 10
  assert(t.x == nil and t[1] == nil and writes.x == 9 and writes[1] == 10)
  local s = setmetatable({false, 3}, {__index = writes})
  assert(s[1.0] == false)
  s[1] = nil
  assert(s[1.0] == 10 and s[2] == 3)
end

do
  local sum = 0
  for i = 5, 1, "-1" do sum = sum + i end
  assert(sum == 15)
  local function rounds(a, b, c)
    local n = 0
    for i = a, b, c do n = n + 1 if n == 4 then break end end
    return n
  end
  local nan, min = 0/0, 0x8000000000000000
  assert(min == -0x1p63 and 0x1p63 ~= ~min and not rawequal(~min, 0x1p63))
  assert(0x1p60 == 1 << 60 and not rawequal((1 << 60) + 1, 0x1p60))
  assert(math.abs(min) == min and math.abs(min + 1) == ~min and math.abs(-42) == math.abs(42))
  assert(rounds(0, nan, 1) == 0 and rounds(0, nan, 1.0) == 1)
  assert(rounds(0, nan, -1) == 4 and rounds(nan, 1, 1) == 1)
  assert(rounds(min + 3, -0x1p63, -1) == 4 and rounds(min, -1/0, 1) == 0)
  assert(rounds(min + 5, min, -2) == 3 and rounds(~min - 5, ~min, 2) == 3)
end

-- A freshly built key compares by contents, even after another lookup has hashed it.
do
  local suffix = "eld"
  local k, t = "fi" .. suffix, {field = 7}
  assert(t[k] == 7 and t[k] == 7)
  t[k] = 8
  assert(t.field == 8 and next(t, k) == nil)
end

-- Array positions must include the integer tag when comparing with a key.
do
  local t = {11, 22}
  t[0], t[-1], t[false], t[true], t[1.5] = 1, 2, 3, 4, 5
  t[3.0] = 33
  assert(#t == 3 and t[1] == 11 and t[2] == 22 and t[3] == 33)
  assert(t[0] == 1 and t[-1] == 2 and t[false] == 3 and t[true] == 4 and t[1.5] == 5)
end

-- Unary minus must leave a preceding local constant alone.
do
  local x = 3
  local y = -x - 1
  assert(x == 3 and y == -4)
end

-- The tag covers the high bits even when the payload is negative.
do
  local lo, hi = -140737488355328, 140737488355327
  local function span(a, b, step)
    local n = 0
    for i = a, b, step do n = n + 1; assert(n <= 7) end
    return n
  end
  for j = 1, 24 do
    assert(span(hi - 2, hi + 4, 1) == 7 and span(lo + 3, lo - 3, -1) == 7)
  end
  assert(lo - 1 < lo and lo < hi and hi < hi + 1 and lo <= lo)
  assert((lo & hi) == 0 and (lo | hi) == -1 and (lo ~ -1) == hi)
end

-- Equal keyword strings can have separate addresses and different preferred slots.
do
  local function put(t) t["end"] = 2 end
  local t = {["end"] = 1}
  put({})
  put(t)
  assert(t["end"] == 2 and next(t, "end") == nil)
end

-- A key that may be a name or a number can change a field.
do
  local t, keys = {x = 1, y = 2}, {"x", 7}
  for i = 1, 2 do t[keys[i]] = i + 10 end
  assert(t.x == 11 and t.y == 2 and t[7] == 12)
end

-- Methods of a text, one of them replaced, and one that is inherited twice.
do
  local s, sub = "hello", string.sub
  local function first(s) return s:sub(1, 1) end
  assert(first(s) == "h")
  string.sub = function(s, i) return i end
  assert(first(s) == 1 and s:lower() == "hello")
  string.sub = sub
  local A, B, C = {}, {}, {}
  A.__index, B.__index, C.__index = A, B, C
  setmetatable(C, B)
  setmetatable(B, A)
  function A:get() return self.x end
  local sum = 0
  for _, m in next, {A, B, C} do sum = sum + setmetatable({x = 2}, m):get() end
  B.get = function() return 5 end
  for _, m in next, {A, B, C} do sum = sum + setmetatable({x = 2}, m):get() end
  assert(sum == 18)
end

-- What a metatable has: a protected one, a method for a call, and an operator that comes later.
do
  local P = {__metatable = "mine"}
  assert(not pcall(setmetatable, setmetatable({}, P), {}))
  local C = {}
  local function add(a, b) return a + b end
  local c = setmetatable({n = 3}, C)
  assert(not pcall(add, c, 1) and not pcall(c, 1))
  C.__add = function(a, b) return a.n + b end
  C.__call = function(self, x) return self.n * x end
  assert(add(c, 1) == 4 and c(5) == 15)
end

-- Objects that get their metatable where they are made, on one way only, or lose it again.
do
  local C = {} C.__index = C
  function C:get() return self.x or "none" end
  local function on(x) local o = {x = x}; return setmetatable(o, C) end
  local function some(x) local o = {x = x}; if x then setmetatable(o, C) end; return o end
  local function either(x) local o = {x = x}; if x then return setmetatable(o, C) else return o end end
  local a = on(1)
  assert(a:get() == 1 and on():get() == "none" and some(2):get() == 2 and either(3):get() == 3)
  assert(some().get == nil and either(false).get == nil)
  assert(setmetatable(a, nil).get == nil and a.x == 1)
end
-- the last argument is a call: one value, several or none, and a last call stays one
do
  local function some(...) local t = {...} return #t, ... end
  local function id(n) return n end
  local function two(a, b) return a, b end
  local n, a, b, c = some(1, two(2, 3)); assert(n == 3 and a == 1 and b == 2 and c == 3)
  n, a, b = some(1, id(2)); assert(n == 2 and a == 1 and b == 2)
  n, a = some(7, (function() end)()); assert(n == 1 and a == 7)
  n = some(1, 2, 3, 4, 5, 6, two(7, 8)); assert(n == 8)
  local function count(n, k) if n == 0 then return k end return count(n - 1, id(k + 1)) end
  assert(count(300000, 0) == 300000)
end
-- a method gets the object that it is taken from, whatever else gets it in another way
do
  local A = {}; A.__index = A
  function A:get() return self.x end
  local B = {}; B.__index = B
  function B:get() return self.n end
  local l = {setmetatable({x = 1}, A), setmetatable({n = 2, x = 3}, B), "text"}
  assert(l[1]:get() == 1 and l[2]:get() == 2 and l[2].get(l[1]) == nil and A.get(l[2]) == 3 and A.get({x = 5}) == 5)
  B.get = A.get; assert(l[2]:get() == 3)
  l[1].get = function(self, z) return self.x + z end; assert(l[1]:get(4) == 5)
end
-- one object, known in one place and not in another: each sees what the other writes, also where its fields have moved to a block of their own
do
  local function new(n) local t = {a = 1, b = 2} if n > 3 then for i = 1, n do t["k" .. i] = i end end return t end
  local function both(x, y, k) local s = 0 for i = 1, 3 do s = s + x.a y.a = i * 10 s = s + x.a x[k] = i s = s + y.b + x.a end return s end
  local small, big = new(1), new(9)
  assert(both(small, small, "b") == 157 and both(big, big, "b") == 157 and both(small, big, "a") == 81 and both(big, small, "a") == 81)
end
-- a loop that fills a list keeps its length and block at hand: others may write the same list meanwhile, end it, or put another in its place
do
  local function fill(a, b, n)
    for i = 1, n do
      a[#a + 1] = i
      if i % 5 == 0 then b[#b] = nil elseif i % 7 == 0 then b[#b + 1] = -i end
      if i % 50 == 0 then a = {a[1]} end
    end
    return a, b
  end
  local x, y = {}, {} for i = 1, 40 do y[i] = i end
  local a, b = fill(x, y, 120) assert(#x == 50 and #a == 21 and a[21] == 120 and #b == 40 + 14 - 24 and b[#b] == 30)
  local a = fill(x, x, 40) assert(a == x and #x == 86 and x[86] == 39)
  local t = {} for i = 1, 300 do t[i] = i t[i + 1] = -i if i == 100 then t[i + 1] = nil end end
  local s = 0 for i = 1, 301 do s = s + t[i] end assert(#t == 301 and s == 300 * 301 // 2 - 300)
  local h = {[4] = "four", [6] = "six"} for i = 1, 3 do h[i] = i end assert(#h == 4 and h[4] == "four") h[5] = 5 assert(#h == 6)
end
-- a value tested again behind ways that met: what the way that came said of it counts, and only that
do
  local function f(t, k, stop)
    local v, out = t[k], ""
    if v then out = out .. "a" if stop == 1 then return out end else out = out .. "b" if stop == 2 then return out end end
    for i = 1, 2 do if v == nil then out = out .. "n" elseif stop == i then break end if v then out = out .. "v" end end
    if not v then if v == nil then out = out .. "N" else out = out .. "F" end end
    return out
  end
  local t = {x = 1, no = false}
  assert(f(t, "x", 0) == "avv" and f(t, "x", 1) == "a" and f(t, "x", 2) == "av" and f(t, "no", 0) == "bF" and f(t, "no", 1) == "bF" and f(t, "no", 2) == "b")
  assert(f(t, "z", 0) == "bnnN" and f(t, "z", 1) == "bnnN" and f(t, "z", 2) == "b")
  local function g(x, y, z, l)
    local n = 0
    for i = 1, 3 do
      local less = x < y
      z = z + 1 l[i] = z
      if less then n = n + 1 elseif l[i] == z then n = n + 10 end
      if less then x = x + 2 else y = y + 1 end
    end
    return n, x, y, z
  end
  local n, x, y, z = g(1, 4, 5, {}) assert(n == 12 and x == 5 and y == 5 and z == 8)
  local n, x, y, z = g(9, 4, 1 << 47, {}) assert(n == 30 and y == 7 and z == (1 << 47) + 3)
  local n, x, y, z = g(1.5, 2, -(1 << 47) - 2, {}) assert(n == 21 and x == 3.5 and y == 4 and z == 1 - (1 << 47))
end
-- numbers from text and back, at the edges of what a float holds
do
  for _, t in next, {{"5e-324", "4.9406564584124654e-324"}, {"2e-324", "0"}, {"0x1p-1075", "0"}, {"1.7976931348623158e308", "1.7976931348623157e+308"}, {"1e400", "inf"},
      {"9007199254740993.0", "9007199254740992"}, {"0x20000000000001000000000000001.0", "1.0384593717069658e+34"}} do
    assert(string.format("%.17g", tonumber(t[1])) == t[2], t[1])
  end
  assert(tonumber("-92233720368547758080") == -0x1.4p66)
  local half = "1.00000000000000011102230246251565404236316680908203125" .. string.rep("0", 800)
  assert(tonumber(half) == 1 and tonumber(half .. "1") == 1 + 0x1p-52)
  assert(tonumber("0xffffffffffffffffff") == -1 and tonumber("-9223372036854775808") == 0x8000000000000000 and string.format("%.0f %.0f %.3f", 0.5, 1.5, 2.0005) == "0 2 2.001")
end
-- lists that lose elements, never had some, or are only as long as they were made; loops and calls that count to an end
do
  local function sum(t, n) local s = 0 for i = 1, n do s = s + (t[i] or 100) end return s end
  local a, b, c, e, m = {1, 2, 3}, {1, nil, 3}, {1, 2, 3, 4}, {nil, nil}, setmetatable({1, 2}, {__index = function(_, i) return i * 1000 end})
  assert(sum(a, 3) == 6 and sum(a, 5) == 206 and sum(b, 3) == 104 and e[1] == nil and #e == 0 and m[2] == 2 and m[3] == 3000)
  c[4] = nil c[3] = nil assert(#c == 2 and c[2] == 2 and c[3] == nil and sum(c, 4) == 203)
  local function put(t, i, v) t[i] = v end put(a, 2, nil) assert(a[1] == 1 and a[2] == nil and a[3] == 3)
  local function count(from, to, by) local n, last = 0 for i = from, to, by do n = n + 1 last = i end return n * 1000 + (last or 0) end
  assert(count(3, 1, -1) == 3001 and count(1, 0, 1) == 0 and count(5, 5, 1) == 1005 and count(1, 10, 4) == 3009 and count(10, 1, -4) == 3002 and count(1.0, 2.0, 0.5) == 3002.0)
  assert(count(0x7ffffffffffffffe, 0x7fffffffffffffff, 1) == 2000 + 0x7fffffffffffffff and count(-0x7fffffffffffffff, -0x7fffffffffffffff - 1, -1) == 2000 - 0x7fffffffffffffff - 1)
  local function down(n, t) if n == 0 then return t[1] end t[n] = t[n] + n return down(n - 1, t) + t[n] end
  local function up(i, t) if i == 9 then return t[8] end t[i] = false return up(i + 1, t) end
  local function power(n, x) if n == 7 then return x end return power(n + 1, x * 3) end
  assert(down(6, {1, 1, 1, 1, 1, 1}) == 29 and up(1, {1, 2, 3, 4, 5, 6, 7, 8}) == false and power(0, 1) == 2187 and power(-40, 1) == 7056148742039409131 and power(1, 1 << 40) == 801543976648704)
end
-- A skipped row can put a multi-row call on top of its own arguments during compaction.
do
  local function digits(a,b,c,d,e,f) return a*100000+b*10000+c*1000+d*100+e*10+f end
  local function pick(x) if x then return 0 end return digits(1,2,3,4,5,6) end
  for i=1,20 do assert(pick(false)==123456 and pick(true)==0) end
end
-- one method for objects of several kinds, each with fields of its own kind
do
  local Tree = {__index = {put = function (self, k, v)
    local n = self.root
    if not n then self.root = self.make(k, v) return end
    while n.next do n = n.next end
    n.next = self.make(k, v)
  end, sum = function (self, f) local s, n = 0, self.root while n do s = s + f(n.value) n = n.next end return s end}}
  local function tree(make) return setmetatable({root = nil, make = make}, Tree) end
  local a = tree(function (k, v) return {key = k, value = v, next = nil} end)
  local b = tree(function (k, v) return {key = k, value = {v}, next = nil} end)
  for i = 1, 5 do a:put(i, i) b:put(i, i * 0.5) end
  assert(a:sum(function (v) return v end) == 15 and b:sum(function (v) return v[1] end) == 7.5)
  a:put('x', 2.5) assert(a:sum(function (v) return v end) == 17.5)
  local n = 0 for _ in next, {p = nil, q = 1} do n = n + 1 end assert(n == 1)
end
-- a text of one byte is the same text, however it was made
do
  local s, seen = 'abcA', {}
  local made = {s:sub(1, 1), string.format('%c', 97), string.lower('A'), 'a' .. '', '' .. 'a', string.format('%s', 'a'), string.sub('xa', 2)}
  for i = 1, #made do assert(made[i] == 'a' and made[i] ~= 'b' and made[i] ~= 'aa' and #made[i] == 1) seen[made[i]] = i end
  assert(seen.a == #made and next(seen, 'a') == nil and seen['b'] == nil)
  assert(string.format('%1s', '') == ' ' and string.format('%1s', '') ~= '' and s:sub(4, 4) == 'A' and string.lower(s:sub(4, 4)) == 'a')
  local z = string.format('%c', 0) assert(#z == 1 and z ~= '' and z == ('x\0'):sub(2, 2) and tostring(7) == '7' and 7 ~= '7')
end
-- floats known to be floats compare as such
do
  local function same(a, b) local p = {x = a + 0.0} local q = {x = b + 0.0} return p.x == q.x, p.x ~= q.x end
  local nan = 0.0 / 0.0
  local e, n = same(1, 1) assert(e and not n) e, n = same(0.0, -0.0) assert(e and not n)
  e, n = same(nan, nan) assert(not e and n) e, n = same(1, 2) assert(not e and n)
end
-- one place in the program that meets tables of many forms, whose fields, classes and classes' classes change behind its back
do
  local function get(t) return t.v end
  local function put(t, x) t.v = x end
  local A, B = {v = 'A'}, {w = 0}
  local M = {__index = A}
  local a, b, c = setmetatable({p = 1}, M), setmetatable({p = 2}, {__index = B}), {q = 1, v = 7}
  for i = 1, 40 do
    assert(get(a) == 'A' and get(b) == nil and get(c) == 7 and get({}) == nil and get({v = i}) == i and get('text') == nil)
  end
  A.v = 'new' assert(get(a) == 'new') A.v = nil assert(get(a) == nil)
  setmetatable(A, {__index = {v = 'far'}}) assert(get(a) == 'far') A.v = false assert(get(a) == false)
  M.__index = function (t, k) return k .. t.p end assert(get(a) == 'v1')
  M.__index = {v = 'other'} assert(get(a) == 'other') setmetatable(a, nil) assert(get(a) == nil)
  put(a, 3) assert(get(a) == 3 and a.p == 1) a.v = nil assert(get(a) == nil)
  local seen
  setmetatable(a, {__newindex = function (t, k, x) seen = k .. x end}) put(a, 4) assert(seen == 'v4' and get(a) == nil)
  setmetatable(a, nil) put(a, 5) setmetatable(a, {__newindex = function () seen = 0 end}) put(a, 6) assert(seen == 'v4' and get(a) == 6)
  for i = 1, 200 do B['n' .. i] = i end put(B, 'big') assert(get(b) == 'big' and get(B) == 'big') B.v = nil assert(get(b) == nil)
  assert(not pcall(get, nil) and not pcall(put, 1, 1))
end

-- A string has no table layout, even before a field has been seen on a table.
do
  local function get(t) return t.key end
  local function put(t) t.key = 3 end
  assert(get('') == nil and not pcall(put, ''))
  local t = {key = 1}
  put(t)
  assert(get(t) == 3 and get('') == nil and not pcall(put, ''))
end

do
  local function hole()
    local t = {nil, 2, 3}
    return t[1] == nil and t[2] == 2 and t[3] == 3
  end
  assert(hole())
end

-- lists that are filled in any order, with gaps, and walked while they get emptied
do
  local seed = 12345
  local function random(n) seed = (seed * 1103515245 + 12345) % 2147483648 return seed // 65536 % n + 1 end
  for round = 1, 200 do
    local t, other, base = {}, {}, random(4) == 1 and random(200) or 0
    if round % 3 == 0 then t.name = 1 other.name = 1 end
    local span = ({4, 16, 30, 60, 300})[random(5)]
    for step = 1, random(120) do
      local k, op = base + random(span) - (random(8) == 1 and 3 or 0), random(10)
      if op < 7 then t[k] = step other['k' .. k] = step
      elseif op < 9 then t[k] = nil other['k' .. k] = nil
      else
        local n = #t
        assert((n == 0 or t[n] ~= nil) and t[n + 1] == nil)
        if op == 9 then t[n + 1] = step other['k' .. n + 1] = step elseif n > 0 then t[n] = nil other['k' .. n] = nil end
      end
      assert(t[k] == other['k' .. k])
    end
    for k = -3, base + span + 5 do assert(t[k] == other['k' .. k]) end
    local left = 0
    for k, v in next, t do
      local name = k == 'name' and k or 'k' .. k
      assert(other[name] == v)
      if k == 'name' or k % 3 > 0 then left = left + 1 else t[k] = nil other[name] = nil end
    end
    for _ in next, other do left = left - 1 end
    assert(left == 0)
  end
  for _, n in next, {5, 31, 100, 1000} do
    local down, halves = {}, {[0] = 7}
    for i = n, 1, -1 do down[i] = i end
    for i = n // 2 + 1, n do halves[i] = i end
    for i = 1, n // 2 do halves[i] = i end
    assert(#down == n and #halves == n and halves[0] == 7)
    for i = 1, n do assert(down[i] == i and halves[i] == i) end
    for k in next, down do down[k] = nil end
    assert(next(down) == nil and #down == 0)
  end
end

-- An object that nobody else gets lives in registers. One that somebody gets on some way stays an object.
do
  local V, kept = {}, {}
  V.__index = V
  local function new(x, y) return setmetatable({x = x, y = y}, V) end
  function V:plus(o) return new(self.x + o.x, self.y + o.y) end
  function V:keeps(i) if i % 7 == 0 then kept[#kept + 1] = self end return self end
  local s, t = 0, 0
  for i = 1, 100 do
    local a = new(i, 0.5)
    local b = a:plus(new(1, i)):keeps(i)
    if i % 2 == 0 then a.x = "two" else b.y = nil end
    a.x, a.y = a.y, a.x
    s = s + a.x
    if a.y == "two" then t = t + b.y elseif b.y == nil then t = t + a.y end
    local boxed = {inner = {n = i}}
    boxed.inner.n = boxed.inner.n + 1
    t = t + boxed.inner.n
    local count = 0
    local function add(n) count = count + n return count end
    for k = 1, 3 do add(k) end
    t = t + count
  end
  assert(s == 50 and t == 2575 + 2500 + 5150 + 600)
  assert(#kept == 14 and kept[1].x == 8 and kept[1].y == nil and kept[2].x == 15 and kept[2].y == 14.5)
end
-- A call that can only reach one of two functions, also when each keeps values of its own.
do
  local A, B = {}, {}
  A.__index, B.__index = A, B
  function A:cost(n) return self.n + n end
  function B:cost(n) return self.n * n, "b" end
  local sum, seen = 0, 0
  for i = 1, 10 do
    local o = setmetatable({n = i}, i % 3 == 0 and A or B)
    local v, w = o:cost(2)
    sum = sum + v
    if w then seen = seen + 1 end
  end
  assert(sum == 18 + 6 + 2 * 37 and seen == 7)
  local function counter(up) local n = 0 if up then return function(k) n = n + k return n end end return function(k) n = n - k return n end end
  local up, down = counter(true), counter(false)
  for i = 1, 4 do local f = i % 2 == 0 and up or down; sum = f(i) end
  assert(sum == 6 and down(0) == -4)
end
-- Loops that end after a few rounds, known before the program runs.
do
  local out, made = {}, {}
  local function put(x) out[#out + 1] = x end
  local function find(l, x) for i = 1, 4 do if l[i] == x then return i end end return false end
  local function tries(l, n)
    for i = 4, 1, -1 do
      if l[i] == n then break end
      if l[i] > n then if tries(l, n + 1) then return i end else l[i] = l[i] + 0 end
    end
    return n > 40
  end
  for i = 1, 3 do made[i] = function() i = i + 1 return i end end
  for i = 1, 3 do put(made[i]() + made[i]()) end
  for x = 0.5, 2, 0.5 do put(x) end
  for i = 10, 1, -4 do for k = i, i + 1 do if k ~= 7 then put(k) end end end
  for i = 5, 4 do put("never") end
  local l = {10, 20, 30, 40}
  put(find(l, 30)) put(find(l, 31)) put(tries(l, 38)) put(tries(l, 41))
  local k, s = 1, 0
  while k < 6 do k = k + 2 if k == 5 then goto on end s = s + k ::on:: end
  repeat k = k - 3 s = s * 2 until k < 0
  put(s)
  for i = 9223372036854775806, 9223372036854775807 do put(i - 9223372036854775807) end
  local t = {}
  for i = 1, #out do t[i] = tostring(out[i]) end
  local all = ""
  for i = 1, #t do all = all .. t[i] .. " " end
  assert(all == "5 7 9 0.5 1.0 1.5 2.0 10 11 6 2 3 3 false false true 80 -1 0 ", all)
end
-- The order of texts, where they part at any byte of a word, end early or hold zeros.
do
  local long = "" for i = 1, 39 do long = long .. "q" end
  local w = {"", "\0", "a", "ab", "ab\0", "ab\0c", "abc", "abcdefgg\255", "abcdefgh", "abcdefgh\0", "abcdefghi", "b", long, long .. "\0", long .. "a", long .. "q", long .. "qa", long .. "\200", "\127", "\128z", "\255"}
  for i = 1, #w do for j = 1, #w do assert((w[i] < w[j]) == (i < j) and (w[i] <= w[j]) == (i <= j) and (w[i] == w[j]) == (i == j)) end end
end
-- Rests and quotients by numbers that are known: made without dividing.
do
local s = 0
local function f(a)
  s = (s * 31 + a % 3 + (a // 3) * 7 + a % 500 + a // 500 + a % 1000003 + a // 1000003 + a % 7 + a // 7 + a % 65535 + a // 65535 + a % 10 + a // 10 + a % 641 + a % 99999999999 + a // 99999999999 + a % 100000000003) % 1000000007
end
for i = -3000, 3000 do f(i) f(i * 500) f(i * 1000003) f(i * 65535 + 1) f(i * 65535 - 1) f(i * 65535) end
local x = 12345
for i = 1, 20000 do x = (x * 1103515245 + 12345) % 281474976710656 // 2 f(x) f(-x) end
assert(s == 328601588)
local t = {} for i = 1, 100000 do local r = (i * 7919) & 65535 t[r % 13 + 1] = (t[r % 13 + 1] or 0) + r // 13 end
local o = 0 for i = 1, 13 do o = o * 3 + t[i] end assert(o == 15445323991877)
end
-- A joined step may read a register only after the rows in front of it have written there.
do
local function squares(n, a, b, c)
  local x, y, z = 1.5, 0.5, 0.5
  for i = 1, n do x = a * b + c y = x * x z = x * x a = a + 1.0 end
  return y, z
end
local function twice(n, a, b, c)
  local x, y, z = 1.5, 0.5, 0.5
  for i = 1, n do x = a * b + c x = y * y z = x * x a = a + 1.0 end
  return x, z
end
local y, z = squares(3, 2.0, 3.0, 0.5) assert(y == 156.25 and z == 156.25)
y, z = twice(3, 2.0, 3.0, 0.5) assert(y == 0.25 and z == 0.0625)
end
-- tables whose metatable is known from birth, seen by code that knows nothing of them
do
  local P = {} P.__index = P
  function P.sum(s) return s.x + s.y end
  local writes = 0
  local W = {__index = P, __len = function() return 77 end, __newindex = function(t, k, v) writes = writes + 1 end}
  local function point(x, y) return setmetatable({x = x, y = y}, P) end
  local function boxed(v) return setmetatable({v = v, n = 1.5}, P) end
  local function bare(a) return {a = a, list = {a, a + 1}} end
  local function watched(v) return setmetatable({v = v, x = 1, y = 2}, W) end
  local all = {}
  for i = 1, 300 do
    all[#all + 1] = point(i, i * 2)
    all[#all + 1] = boxed(i % 3 ~= 0 and i or nil)
    all[#all + 1] = bare(i)
    all[#all + 1] = watched(i % 2 == 0 and i or nil)
  end
  local s, n = 0, 0
  for i = 1, #all do
    local t = all[i]
    for k, v in next, t do n = n + #k if v ~= t.list or not v then s = s + v end end
    if t.sum and t.x then s = s + t:sum() end
    t.v = 5 t[1] = i
    for k, v in next, t do n = n + 1 end
  end
  assert(s == 370950 and n == 7400 and writes == 450)
  local a, b, c = point(1, 2), boxed(nil), watched(nil)
  a.z = 1 b.v = 5 a.x = nil a.x = 7 c.v = 1 c[1] = 2 c.x = 3
  a[1] = 1 a[2] = 2
  assert(a.z == 1 and a[1] == 1 and a[2] == 2 and b.v == 5 and a.x == 7 and #a == 2 and b.n == 1.5)
  assert(c.v == nil and c[1] == nil and c.x == 3 and #c == 77 and writes == 452)
  setmetatable(a, nil)
  a.w = 1
  assert(a.w == 1 and #a == 2 and a.sum == nil and a ~= b and a == a and c:sum() == 5)
  assert(not pcall(function() return a:sum() end))
end
-- A running loop is compiled once for what its registers hold: the next call that runs into it with the same finds it, one with other values doesn't.
do
  local function sum(n, step) local s = step - step for i = 1, n do s = s + step end return s end
  for round = 1, 3 do assert(sum(60000, 1) == 60000 and sum(60000, 0.5) == 30000.0) end
  local function long(t, n) local k = 0 for i = 1, n do k = k + #t[i % 2 + 1] end return k end
  for round = 1, 3 do assert(long({"a", "bcd"}, 60000) == 120000 and long({{1, 2}, {}}, 60000) == 60000) end
end
-- Whole numbers of either sign divided by a constant, a power of two or not, once it is compiled.
do
  local function parts(a) return a // 4 + a // 8 * 3 + a // 7 * 5 + a // 4096 * 7, a % 4 + a % 8 * 3 + a % 7 * 5 + a % 4096 * 7 end
  local function parts_of(a, b, c, d, e) return a // b + a // c * 3 + a // d * 5 + a // e * 7, a % b + a % c * 3 + a % d * 5 + a % e * 7 end
  for i = -60, 60 do
    local a, b = parts(i * 137)
    local c, d = parts_of(i * 137, 4, 8, 7, 4096)
    assert(a == c and b == d)
  end
end
-- A function that calls itself with several kinds of tables. In a finished program a call may move on to a version made for another one.
do
  local function sum(t) if type(t) ~= "table" then return 3 end return 13 + sum(t.b) + sum(t.n) end
  local late = {}
  for i = 1, 2 do assert(sum({n = i}) == 19) end
  late.b = {}
  assert(sum(late) == 35)
end
-- A number field of a table that is there from the start, read by a function that may get nil too.
do
  local function sum(t, d) if d <= 0 then return 2 end return t.n * 3 + sum(t.b, d - 1) * 7 end
  local own = {n = 3}
  for i = 1, 5 do own.b = own own.n = i assert(sum(own, 3) == i * 171 + 686) end
end
-- An empty text that the program makes equals any other.
do
  local s, i = "caught", 6
  local function after() i = i + 1 return s:sub(i, i) end
  assert(after() == "" and not (after() ~= "") and after() == s:sub(9, 9) and #after() == 0)
  local t = {[""] = 1} assert(t[after()] == 1 and t[after() .. ""] == 1)
end
-- What a round of a loop makes is given back at its end, unless something older holds it: a field, a list, a variable, a metatable, a function.
do
  local function pair(a, b) return {a = a, b = b} end
  local function total(t) local n = 0 while t do n = n + t.b t = t.a end return n end
  local sum, first, last, list, box, call = 0, nil, nil, {}, {}, nil
  for i = 1, 300 do sum = sum + total(pair(pair(nil, i), 1)) end
  assert(sum == 45450)
  for i = 1, 300 do local t = pair(nil, i) if i == 7 then first = t end end
  for i = 1, 300 do local t = pair(last, i) last = t end
  for i = 1, 300 do local t = pair(nil, i) if i % 100 == 0 then list[#list + 1] = t end end
  for i = 1, 300 do local t = pair(pair(nil, i), 0) if i == 9 then box.x = t.a end end
  for i = 1, 300 do local t = pair(nil, i) if i == 11 then call = function() return t.b end end end
  for i = 1, 300 do local s = "n" .. i if i == 13 then box.s = s end end
  for i = 1, 300 do local big = (1 << 60) + i if i == 17 then box.i = big end end
  for i = 1, 300 do
    local kept = pair(nil, 0)
    for k = 1, 5 do local t = pair(nil, k) if k == 3 then kept.a = t end end
    for k = 1, 5 do local t = pair(nil, 100) if t.b == 0 then break end end
    assert(total(kept) == 3)
  end
  assert(first.b == 7 and total(last) == 45150 and #list == 3 and list[1].b == 100 and list[3].b == 300)
  assert(box.x.b == 9 and call() == 11 and box.s == "n13" and box.i == (1 << 60) + 17)
end
-- What comes behind an `if` whose test has two ways is compiled once, not once per way.
do
  local function kept(a, b, c, d)
    for i = 1, 40000 do
      a = a + 1.5 b = b * 0.5 c = c - 1 d = d + i
      if a > 1e6 or a < -1e6 then a = 0 end
      if b > 1e6 or b < -1e6 then b = 0 end
      if c > 1e6 or c < -1e6 then c = 0 end
      if d > 1e6 or d < -1e6 then d = 0 end
      if a > 1e6 or a < -1e6 then a = 1 end
      if b > 1e6 or b < -1e6 then b = 1 end
      if c > 1e6 or c < -1e6 then c = 1 end
      if d > 1e6 or d < -1e6 then d = 1 end
      if a > 1e6 or a < -1e6 then a = 2 end
      if b > 1e6 or b < -1e6 then b = 2 end
      if c > 1e6 or c < -1e6 then c = 2 end
      if d > 1e6 or d < -1e6 then d = 2 end
      if a > 1e6 or a < -1e6 then a = 3 end
      if b > 1e6 or b < -1e6 then b = 3 end
      if c > 1e6 or c < -1e6 then c = 3 end
      if d > 1e6 or d < -1e6 then d = 3 end
      if a > 1e6 or a < -1e6 then a = 4 end
      if b > 1e6 or b < -1e6 then b = 4 end
      if c > 1e6 or c < -1e6 then c = 4 end
      if d > 1e6 or d < -1e6 then d = 4 end
    end
    return a, b, c, d
  end
  local a, b, c, d = kept(1, 2, 3, 4)
  assert(a == 60001 and b == 0 and c == -39997 and d == 399955)
end
-- A function that calls itself while its code is replaced passes all that the interpreter wants.
do
  local calls, sum = 0, 0
  local o = {}
  function o:f(a, b, c)
    calls = calls + 1 if calls > 3000 then return 3 end
    if c >= 9 then return sum % 7 + 6 end
    local x = o:f(a, b + 1, c + 1) sum = (sum + x) % 100003
    x = o:f(c % 5, sum % 5, c + 1) sum = (sum + x) % 100003
    x = o:f(3, b + 1, c + 1) sum = (sum + x) % 100003
    return o:f(0, 1, c + 1)
  end
  for i = 1, 4 do calls = 0 assert(o:f(1, 4, i % 3) == 3) end
  assert(sum == 84040)
end
-- Functions that call themselves with a known number: few numbers, many, some that change on the way, and none.
do
  local n, seen = 0, {}
  local function down(k, step) n = n + 1 if k == 0 then return step end seen[k] = (seen[k] or 0) + step return down(k - 1, step) + 1 end
  local function up(k, most) n = n + 1 if k >= most then return k end for i = 1, k do n = n + i end return up(k + 1, most) + up(k + 2, most) end
  local function changed(k) n = n + 1 if k < 1 then return 0 end k = k - 1 return changed(k) + k end
  local function both(k, s) if k == 0 then return s end if s == 9 then s = 0 end return both(k - 1, s + 1) end
  assert(down(6, 2) == 8 and down(40, 1) == 41 and down("3" + 0, 5) == 8 and seen[3] == 8 and seen[40] == 1)
  assert(up(1, 7) == 155 and changed(12) == 66 and changed(2.5) == 2.0 and both(12, 3) == 6 and not pcall(down, nil, 1))
  assert(n == 399)
end
-- The empty text looks like nothing that a site has met before.
do local s = "" for i = 1, 3 do assert(not pcall(function() s.x = 1 end) and s.x == nil and s:rep(2) == "" and s:len() == 0) end end
-- Nil, other layouts and other functions at a place that live code knows.
do
  local function at(t) return t.v end
  local plain, other, behind, n = {v = 1}, {w = 1, v = 2}, setmetatable({v = nil}, {__index = {v = 5}}), 0
  for i = 1, 6000 do n = n + at(plain) end
  plain.v = nil for i = 1, 6000 do if at(plain) then n = n + 1 end end
  for i = 1, 6000 do n = n + at(other) + at(behind) if at(plain) then n = 0 end end
  assert(n == 48000)
  local same = {check = assert, add = math.max}
  local function use(a) return same.check(same.add(a, 1)) end
  for i = 1, 6000 do n = n + use(1) end
  same.add = math.min for i = 1, 6000 do n = n + use(0) end
  same.check = function(a) return a + 1 end for i = 1, 6000 do n = n + use(0) end
  assert(n == 60000)
  -- A library function that takes its arguments in a list, kept in an object as a method is.
  local kept = {of = math.max} local function most(o, a, b) return o.of(a, b) end
  n = 0 for i = 1, 6000 do n = n + most(kept, i % 7, 3) end
  assert(n == 23142)
end
-- A constructor may write nil where another object with the same names holds a number: code that knows the number's place asks the class for this one.
do
  local other = {{last_of = 1}, {first_of = 2}, {first_of = 1, last_of = 2}}
  local class = {__index = {last_of = 20}}
  local function last(o) return o.last_of end
  local list, n = {}, 0
  for i = 1, 8 do list[i] = setmetatable({first_of = false, last_of = nil}, class) end
  for i = 9, 16 do list[i] = setmetatable({first_of = i, last_of = i}, class) end
  for i = 1, 6000 do n = n + last(list[i % 16 + 1]) end
  assert(n == 97500)
  for i = 1, 6000 do n = n + last(list[i % 8 + 9]) end
  list[9].last_of = nil for i = 1, 6000 do n = n + last(list[i % 8 + 9]) end
  assert(n == 97500 + 75000 + 83250)
end
-- Another __index in a metatable ends the code that counts on its classes, more than once.
do
  local A, B, s = {f = function() return 1 end}, {f = function() return 2 end}, 0
  local M = {__index = A} local o = setmetatable({}, M)
  for i = 1, 8000 do if i == 4000 then M.__index = B end if i == 6000 then M.__index = A end s = s + o:f() end
  local p = setmetatable({}, {__index = B})
  for i = 1, 4000 do if i == 2400 then B.f = A.f end s = s + p:f() end
  assert(s == 16399)
end
-- require keeps the original package table, including changes made after startup.
do
  local p = package
  package = nil
  collectgarbage()
  p.preload.probe = function() return p end
  assert(require("probe") == p and p.loaded.probe == p)
  package = p
end
-- Writes into a list ask for no metatable: who gives a table one with __newindex, or gives __newindex to one in use, sees to it that they still get there.
do
  local seen, plain, late = 0, {}, {__index = {}}
  local M = {__newindex = function(t, k, v) seen = seen + 1 if k % 2 == 0 then rawset(t, k, v) end end}
  local function fill(t, from, to) for i = from, to do t[i] = i end end
  local a, b, c = setmetatable({1, 2, 3}, M), setmetatable({}, late), setmetatable({7}, {__newindex = plain})
  fill(a, 1, 9) assert(seen == 6 and a[#a] and a[#a + 1] == nil and rawlen(a) == #a and a[5] == nil and a[8] == 8)
  fill(b, 1, 100) assert(seen == 6 and #b == 100)
  for i = 1, 3 do late["__newindex"] = i == 2 and M.__newindex or nil fill(b, i * 100 + 1, i * 100 + 10) end
  assert(seen == 16 and b[201] == nil and b[202] == 202 and rawget(b, 110) == 110)
  fill(c, 1, 3) assert(c[1] == 1 and c[2] == nil and plain[3] == 3)
  setmetatable(a, nil) fill(a, 5, 12) assert(seen == 16 and #a == 12)
  local sum = 0 for k in next, b do sum = sum + k end
  assert(sum == 5050 + 1055 + 1030 + 3055)
end
-- Long field lists and argument lists must leave locals and captures intact on a replay.
do
  local fields, args = "", ""
  for i = 1, 130 do
    fields = fields .. "do local t={} t.x=1 x=x+t.x end "
    args = args .. i .. ","
  end
  local src = "local x=0 local function get() return x end " .. fields .. "return (function(...) return ({...})[131] end)(" .. args .. "get())"
  for i = 1, 2 do assert(assert(load(src))() == 130) end
end
-- A last call takes over the frame of its caller, also where it needs a larger one, and what its registers hold lives through collections.
do
  local function wide(self, a, b) local t, u, v, w, x, y, z, p, q, r = {a}, {b}, a, b, a + b, a - b, {}, 1, 2, {self}; collectgarbage() return t[1] + u[1] + x + y + p + q + #r + r[1].n end
  local o = {n = 5, wide = wide}
  function o:pass(a, b) return self:wide(a, b) end
  local function round(n, s) if n == 0 then return s end return round(n - 1, {s[1] + 1}) end
  local function none() return end
  local function gives() return none() end
  for i = 1, 20 do assert(o:pass(i, 2) == 3 * i + 11) end
  assert(round(100000, {0})[1] == 100000 and select('#', gives()) == 0 and select('#', (gives())) == 1)
  assert(not pcall(function() return o.missing(1, 2) end))
  assert(coroutine.wrap(function(a) return o:pass(coroutine.yield(a), 2) end)(1) == 1)
  -- a place that called a function for the first time and then meets nil
  local function each(t) for i = 1, 2 do local f = t[i] f(i) end end
  assert(not pcall(each, {function(x) return x end}))
end
do -- == with a literal that is equal to nothing but itself, on either side and with every kind of value
  local seen = {}
  for i, x in ipairs({"a", "ab", "", 0, 0/0, true, false, {}, print, n = 0}) do
    seen[i] = ("a" == x and 1 or 0) + (x ~= "a" and 2 or 0) + (true == x and 4 or 0) + (x == false and 8 or 0) + (nil == x and 16 or 0) + ("" == x and 32 or 0)
    if x == "a" then assert(i == 1) elseif "ab" == x then assert(i == 2) elseif false == x then assert(i == 7) end
  end
  assert(table.concat(seen, " ") == "1 2 34 2 2 6 10 2 2" and not (setmetatable({}, {__eq = function() return true end}) == "a"))
end
do -- a name read in front of arithmetic that finds nothing in the table: the metatable is asked once, and nil fails as ever
  local asked = 0
  local meta = {__index = function(t, k) asked = asked + 1 if k == "far" then return 2.5 end end}
  local function kind(l) local t = {k = 1.5, l = l} t.far = 1.5 return t end
  local function steps(o, p, a, b)
    o.k = o.k - a * p.far * b
    o.k = o.k + a * p.far * b
    o.k = o.k + a * p.far
    return p.far * a * b + p.far
  end
  local near, o = kind(1), kind(2)
  for i = 1, 50 do assert(steps(o, near, 0.5, 2.5) == 1.5 * 0.5 * 2.5 + 1.5) end
  local function met(v) local t = setmetatable(kind(3), meta) t.far = v return t end
  assert(asked == 0 and steps(o, met(nil), 0.5, 2.5) == 2.5 * 0.5 * 2.5 + 2.5 and asked == 5)
  assert(steps(o, met(3), 0.5, 2.5) == 3 * 0.5 * 2.5 + 3 and steps(o, met("3"), 0.5, 2.5) == 3 * 0.5 * 2.5 + 3 and steps(o, met(2), 3, 4) == 26 and asked == 5)
  local none = kind(4) none.far = nil
  local k = o.k
  local ok, text = pcall(steps, o, none, 0.5, 2.5)
  assert(not ok and text:find("nil") and o.k == k, text)
  assert(0/0 ~= steps(o, met(0/0), 0.5, 2.5) and asked == 5)
end
do -- a function that calls itself with its other arguments changed, and ends by calling another one: near the end and beyond it
  local moves, wrong = 0, 0
  local top = {{}, {}, {}}
  local function move(from, to)
    local d = table.remove(top[from])
    if top[to][#top[to]] and top[to][#top[to]] < d then wrong = wrong + 1 end
    top[to][#top[to] + 1] = d
    moves = moves + 1
  end
  local function disks(n, from, to)
    if n == 1 then move(from, to)
    else
      local other = 6 - from - to
      disks(n - 1, from, other) move(from, to) disks(n - 1, other, to)
    end
  end
  for n = 1, 9 do
    for i = n, 1, -1 do top[1][#top[1] + 1] = i end
    moves = 0
    disks(n, 1, 3) disks(n, 3, 2)
    assert(moves == 2 * (2 ^ n - 1) and wrong == 0 and #top[2] == n and top[2][n] == 1)
    top[2] = {}
  end
  local function down(n, a, b) if n <= 0 then move(1, 1) return a - b end return down(n - 1, 6 - a - b, a) + down(n - 2, b, 6 - a - b) end
  top[1] = {1}
  assert(down(-3, 1, 2) == -1 and down(2, 1, 2) == down(2, 1, 2) and down(6.5, 1, 2) == down(7, 1, 2))
end

do -- a division by a number that is known is none
local function d(v) return v + #"" end
local hide = {} for _, v in ipairs({1,2,3,4,7,8,10,16,64,1000,1024,65536,1<<32}) do hide[v] = v end
d = function(v) local q = 0 for k, w in pairs(hide) do if k == v then q = w end end return q end
local function same(x, y) assert(x == y and math.type(x) == math.type(y)) end
local function all(a)
  same(a // 1, a // d(1)) same(a % 1, a % d(1)) same(-(-a // 1), -(-a // d(1)))
  same(a // 2, a // d(2)) same(a % 2, a % d(2)) same(-(-a // 2), -(-a // d(2)))
  same(a // 3, a // d(3)) same(a % 3, a % d(3)) same(-(-a // 3), -(-a // d(3)))
  same(a // 4, a // d(4)) same(a % 4, a % d(4)) same(-(-a // 4), -(-a // d(4)))
  same(a // 7, a // d(7)) same(a % 7, a % d(7)) same(-(-a // 7), -(-a // d(7)))
  same(a // 8, a // d(8)) same(a % 8, a % d(8)) same(-(-a // 8), -(-a // d(8)))
  same(a // 10, a // d(10)) same(a % 10, a % d(10)) same(-(-a // 10), -(-a // d(10)))
  same(a // 16, a // d(16)) same(a % 16, a % d(16)) same(-(-a // 16), -(-a // d(16)))
  same(a // 64, a // d(64)) same(a % 64, a % d(64)) same(-(-a // 64), -(-a // d(64)))
  same(a // 1000, a // d(1000)) same(a % 1000, a % d(1000)) same(-(-a // 1000), -(-a // d(1000)))
  same(a // 1024, a // d(1024)) same(a % 1024, a % d(1024)) same(-(-a // 1024), -(-a // d(1024)))
  same(a // 65536, a // d(65536)) same(a % 65536, a % d(65536)) same(-(-a // 65536), -(-a // d(65536)))
  same(a // 4294967296, a // d(4294967296)) same(a % 4294967296, a % d(4294967296)) same(-(-a // 4294967296), -(-a // d(4294967296)))
end
for _, near in ipairs({0, 64, 1000, 1 << 31, 1 << 46, 1 << 47, 1 << 53, 1 << 61, 1 << 62, math.maxinteger}) do
  for off = -9, 9 do all(near + off) all(-near + off) end
end
for a = -40, 40 do all(a) all(a + 0.5) end
local function quotient_and_remainder(a, b)
  local q, r = a // b, a % b
  assert(q * b + r == a and r >= 0 and r < b)
end
for _, a in ipairs({math.mininteger, math.maxinteger, -100003, -7, -1, 0, 1, 7, 100003}) do
  quotient_and_remainder(a, 100003)
end
end

-- a method for one operation says nothing about the others, and each is found however it came into the metatable
do
  local function unknown(i) return ({3, 2.5, "7", setmetatable({n = 5}, M)})[i] end
  M = {__close = function() end, __eq = function() return true end}
  local function all(f) local r = {} for i = 1, 4 do local ok, v = pcall(f, unknown(i)) r[i] = ok and (type(v) == "table" and "t" .. v.n or tostring(v)) or "-" end return table.concat(r, " ") end
  local add, cat, len, band = function(x) return x + 1 end, function(x) return x .. "!" end, function(x) return #x end, function(x) return (x | 1) & 7 end
  assert(all(add) == "4 3.5 8 -" and all(cat) == "3! 2.5! 7! -" and all(len) == "- - 1 0" and all(band) == "3 - - -")
  M.__concat = function(a, b) return setmetatable({n = 6}, M) end
  assert(all(cat) == "3! 2.5! 7! t6" and all(add) == "4 3.5 8 -")
  M["__" .. "add"] = function(a, b) return {n = 9} end
  rawset(M, "__len", function() return "long" end)
  for _, k in ipairs {"__bor", "__band"} do M[k] = function(a, b) return setmetatable({n = k == "__bor" and 1 or 2}, M) end end
  assert(all(add) == "4 3.5 8 t9" and all(len) == "- - 1 long" and all(band) == "3 - - t2")
  local x = tonumber(arg and arg[99] or "12") x = (x + 3) & 255
  do local c <close> = setmetatable({}, M) x = x * 2 end
  assert(x == 30 and math.type(x) == "integer" and tonumber("z", 36) == 35 and tonumber("8", 8) == nil and not pcall(tonumber, 8, 8) and tonumber("0x1p4") == 16.0)
end
assert(tostring(io.stdout):sub(1, 6) == "file (")
-- Loops with a known number of rounds: in one line, four at a time, none; and a mask that only the value behind the loop needs.
do
  local function rounds(n)
    local x, y = 5, 0
    for j = 1, n do
      local s, u = x, j
      for k = 1, 50 do s = ((s * 57 + k) ~ j) & 65535 end
      for k = 3, 123 do u = (u * 31 - k) & 0xffffff end
      for k = 1, 0 do u = u + 1 end
      y = y + s % 13 + u % 7
      x = (x + s) & 65535
    end
    return x, y
  end
  local x, y = rounds(tonumber("1000"))
  assert(x == 15301 and y == 9327)
end
-- A number too large for its word gets an object of its own before the list that takes it is looked at: to make that one may move the list.
do
  local function last(a, ...) return 2, select(2, ...), a end
  for i = 1, 20000 do
    local y = (1 << 62) + i
    local c, b, a = last(y, nil, i)
    assert(c == 2 and b == i and a == y)
  end
end
-- A function with more registers than a word has bits: its loops are entered while they run, end, and are left where a value changes its kind.
do
  local text = { "local t, n = {}, 20000" }
  for i = 0, 89 do text[#text + 1] = ("local v%d = %d"):format(i, i) end
  text[#text + 1] = [[for i = 1, n do v70 = v70 + i v80 = v80 * 1.5 % 7 t[i] = v70 v85 = (v85 ~ i) & 65535 end
    for i = 1, n do v1 = v1 + t[i] if i % 1000 == 0 then t[i] = "x" .. i end end
    for i = 1, n do local a = t[i] if type(a) == "string" then v2 = v2 + #a else v2 = v2 + a end v88 = v2 end
    return v1, v2, v70, v85, v88, v89 ]]
  local a, b, c, d, e, f = load(table.concat(text, "\n"))()
  assert(a == 1333534740001 and b == 1332099633713 and c == 200010070 and b == e and f == 89)
end
-- a table that adds, in a loop that is hot: what isn't a number is still asked for after all that one may be
do
  local x, o = 5, setmetatable({v = 3}, {__add = function(a, b) return a.v + b end})
  for _ = 1, 1000000 do x = o + x end
  assert(x == 3000005)
end
