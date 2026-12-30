-- A learned field can become nil and acquire an __index while the program runs ahead.
local function read(t) return t.value end
local record = {value=4}
assert(read(record) == 4)
record.value = nil
assert(read(record) == nil)
setmetatable(record, {__index=function() return 7 end})
assert(read(record) == 7)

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
-- tables whose list has room for every key that they ever get: holes, nil, length, keys beyond, other tables in the same place, and objects that move
do
  local function filled(n, v) local t = {} for i = 1, 50 do if i <= n then t[i] = v end end return t end
  local function total(t, n) local s = 0 for i = 1, n do if t[i] then s = s + t[i] end end return s end
  local function churn() local s = 0 for i = 1, 30000 do local x = {i, i + 1, i + 2} s = s + x[1 + i % 3] end return s end
  local kept = {filled(50, 2), filled(3, 5)}
  assert(total(kept[1], 60) == 100 and total(kept[2], 60) == 15 and kept[2][4] == nil and kept[1][51] == nil and kept[1][0] == nil)
  local function holes(k) local t = {} t[3] = "c" t[1] = "a" if k then t[2] = "b" end return t end
  local a, b = holes(false), holes(true)
  churn()
  assert(a[1] == "a" and a[2] == nil and a[3] == "c" and #b == 3 and b[2] == "b" and a[1.0] == "a" and b[4] == nil)
  local function ends(n) local t = {1, 2, 3, 4} for i = 4, n, -1 do t[i] = nil end return #t, t end
  local n, t = ends(3 + #arg * 0) assert(n == 2 and t[3] == nil and t[2] == 2)
  t[3] = 9 assert(#t == 3)
  local function mixed(w) local t = w and {} or {x = 1, y = 2} for i = 1, 5 do t[i] = i * i end return t end
  local p, q = mixed(true), mixed(false)
  churn()
  assert(p[5] == 25 and q[5] == 25 and q.x == 1 and q.y == 2 and p.x == nil and total(p, 9) == 55 and total(q, 9) == 55)
  local m = setmetatable({}, {__index = function(_, k) return k * 10 end})
  for i = 1, 4 do m[i] = i end
  assert(m[2] == 2 and m[7] == 70 and m[5] == 50)
  local keys = {} for i = 1, 3 do keys[i] = {i} end
  local seen = {} for i = 1, 3 do seen[keys[i]] = i end
  churn()
  for i = 1, 3 do assert(seen[keys[i]] == i) end
  local grid = {} for i = 1, 8 do grid[i] = {} for j = 1, 8 do grid[i][j] = i * j end end
  churn()
  local s = 0 for i = 1, 8 do for j = 1, 8 do s = s + grid[i][j] end end
  assert(s == 1296)
end
-- What is done ahead begins again where a loop can't be finished: the arguments are still those of the run.
for i = 1, 2 do end
assert(#arg == 0 and arg[1] == nil)
-- A constant that a loop keeps in a register doesn't take the place of what the ways out of it need.
local function sieve(flags, size)
  local c = 0
  for i = 2, size do
    if flags[i - 1] then
      c = c + 1
      local k = i + i
      while k <= size do flags[k - 1] = false k = k + i end
    end
  end
  return c
end
for _ = 1, #arg + 2 do
  local flags = {} for i = 1, 30 do flags[i] = true end
  assert(sieve(flags, 30) == 10)
end
-- A function that gets functions is made for each of them: what each keeps stays its own.
local function each(t, f) for i = 1, #t do f(t[i]) end end
for _ = 1, #arg + 2 do
  local t, s, m, u = {3, 9, 4}, 0, 0, {}
  each(t, function(x) s = s + x end)
  each(t, function(x) if x > m then m = x end end)
  each(t, function(x) u[#u + 1] = x .. "" end)
  each({t, u}, function(l) each(l, function(x) s = s .. x end) end)
  assert(s == "16394394" and m == 9 and u[2] == "9")
end
-- The string metatable can be changed through the result of getmetatable.
do
  local mt = getmetatable("")
  local saved = mt.__index
  for i = 1, 3 do
    mt.__index = {sub = function() return i end}
    collectgarbage()
    assert(("abc"):sub(2) == i)
    mt.__index = saved
    assert(("abc"):sub(2) == "bc")
  end
end
