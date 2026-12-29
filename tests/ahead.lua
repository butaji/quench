-- What is done ahead ends in the way of a call that gets several values. The way not taken gives no value.
local function two(a) return a, 2 end
os.clock(two(1))
-- The comparison yields a plain truth word. The loop writes through __newindex.
local sink = {}
local t = setmetatable({[1] = 1}, {__newindex = sink})
local calls = 0
local mt = {__eq = function() calls = calls + 1; return 0 end}
local x, y = setmetatable({}, mt), setmetatable({}, mt)
t[1] = 22
assert(t[1] == 22 and sink[1] == nil)
t[1] = nil
for i = 1, 2 do
  t[i] = i
  assert(sink[i] == i and t[i] == nil)
end
-- A metatable built before the loop can still run a method after it.
assert(not (x ~= y) and x == x and calls == 1)

-- Each name prefers the first slot. The second write can grow the pair.
local a, b = {left=0}, {right=0}
local function pair(x)
  local t = {left=x, right=x+1}
  return t.left + t.right
end
for i=1,100 do assert(pair(i)==2*i+1) end
-- A function made while the program runs that gives its arguments back.
local function rest(...) return ... end
assert((rest(7)) == 7 and (rest(8, 9)) == 8 and (rest()) == nil)

-- A boxed integer in a mixed array must still wrap as an integer.
local wide = {0x7fffffffffffffff, 1}
for i=1,2 do assert((wide[i]+1 < 0) == (i == 1)) end
-- fields that always hold one kind of number: at the edges of what fits, while objects move, in sets, with metatables, and where another kind comes in
do
  local function point(x, y) return {x = x, y = y, tag = "p"} end
  local function count(n) return {n = n, next = nil} end
  local P = {} P.__index = P
  function P.new(a) return setmetatable({f = a + 0.5, i = a // 1 | 0}, P) end
  function P:move(d) self.f = self.f + d self.i = self.i + 1 return self.f end
  do
    local points, counts, both = {}, {}, {}
    for i = 1, 3000 do
      local p, c, o = point(i, -i), count(i), P.new(i)
      p.x = p.x * 281474976710656 p.y = p.y - 0x7fffffffffffffff
      o:move(0.25) c.n = c.n + 1
      if i % 10 == 0 then local n = #points + 1 points[n] = p counts[n] = c both[n] = o end
    end
    for _ = 1, 3 do local waste = {} for i = 1, 60000 do waste[i % 100 + 1] = {i, point(i, i)} end end
    for j = 1, #points do
      local p, c, o, i = points[j], counts[j], both[j], j * 10
      assert(p.x == i << 48 and p.y == -i - 0x7fffffffffffffff and p.tag == "p" and c.n == i + 1 and c.next == nil)
      assert(o.f == i + 0.75 and o.i == i + 1 and tostring(o.i) == tostring(i + 1) and 7 // o.i == 7 // (i + 1))
    end
    local z = P.new(0) z.f = -0.0 assert(1 / z.f == -1e999) z.f = 0 / 0 assert(z.f ~= z.f)
  end
  do -- two kinds of tables under one name, one of them with another kind of number
    local function a(v) return {size = v, a = 1} end
    local function b(v) return {size = v + 0.5} end
    local s = 0 for i = 1, 10 do local t if i % 2 == 0 then t = a(i) else t = b(i) end t.size = t.size + 1 s = s + t.size end assert(s == 67.5)
  end
  do -- the name comes at run time, or through a metatable
    local base = {w = 7} base.__index = base
    local function c(v) return setmetatable({v = v}, base) end
    local names, s = {"v", "w"}, 0 for i = 1, 4 do local t = c(i) t.v = t.v + 1 s = s + t[names[i % 2 + 1]] + t.w end assert(s == 50)
  end
  do local function up(o) return function() o.k = o.k + 1 return o.k end end local f = up({k = 1 << 62}) for i = 1, 5 do f() end assert(f() == (1 << 62) + 6) end
end
-- The entry guard holds, but the step can skip the limit. Keep the exit test.
do
  local a = {}
  for i = 1, 6 do a[i] = i end
  local n, j = #a, 1
  if n >= 1 then
    repeat
      if n < j then break end
      j = (j + 2) & 65535
    until j == n or j == 9
  end
  assert(j == 7)
end
-- fields of a table that is there from the start: set before every read, or perhaps not
do
  local m, a, b, c, e, h, k, w, z = {}, {}, {}, {}, {}, {}, {}, {}, {}
  function m:get() return self.x end
  function m:add() self.x = self.x + 1 return self.x end
  function m:go(n) self.x = n for i = 1, 3 do self:add() end return self:get() end
  assert(m:get() == nil and not pcall(m.add, m) and m:go(5) == 8 and m:go(2.5) == 5.5)
  function a:read() return self.y end
  function a:maybe(c) if c then self.y = 1 end return self:read() end
  assert(a:maybe(arg[1] == "x") == nil and a:maybe(true) == 1 and a:maybe(false) == 1)
  function b:read() return self.z end
  function b:run(n) for i = 1, n do self.z = i end return self:read() end
  assert(b:run(#arg - 1000) == nil and b:run(3) == 3)
  function c.f() return c.w end
  local keep = c.f
  assert(keep() == nil) c.w = 1.5 assert(keep() == 1.5)
  e.__index = e
  function e:set() self.q = 0 for i = 1, 5 do self.q = self.q + i end return self.q end
  local o = setmetatable({}, e)
  assert(o.q == nil and e:set() == 15 and o.q == 15 and o:set() == 15)
  function h:up() self.n = self.n * 3 return self.n end
  function h:run() self.n = 1 << 40 for i = 1, 30 do self:up() end return self.n end
  assert(h:run() == -3857129671191691264)
  function k:run() self.k = 281474976710655 self.g = 0 for i = 1, 100000 do self.k = self.k + 1 self.g = #{i, i} + self.g end return self.k + self.g end
  assert(k:run() == 281474977010655)
  function w:read() return self.a, self.b end
  function w:run(x) local _ = x and (function() self.a = 1 end)() if x then return self:read() end self.a, self.b = 3, 4 return self:read() end
  local p, q = w:run(false) assert(p == 3 and q == 4)
  p, q = w:run(true) assert(p == 1 and q == 4)
  function z:read() return z.i end
  function z:run() pcall(function() error("no") z.i = 1 end) return self:read() end
  assert(z:run() == nil)
end
