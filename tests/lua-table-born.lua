require "tests.lib.rest" -- A table whose fields are set right after it is made behaves as the statements say, whatever the values are.
local function room(n) local t = {}; t.n = n; return t end
local function own(n) local t = {a = 1}; t.b = t.a + n; t.c = n; return t end
local function twice(n) local t = {}; t.a = n; t.a = n + 1; return t end
local function none(n) local t = {}; t.a = nil; t.b = n; return t end
local function mixed(n) local t = {n, n + 1}; t.size = 2; t[3] = 7; return t end
local function calls(n) local t = {}; t.f = (function() return t end); t.g = select('#', 1, 2, 3); t.h = select(2, 5, 6, 7); return t end
local function outer(n) local t = {x = n}; do local s = t; local t = {}; t.up = s; t.x = s.x; return t end end
local function shadow(t) local r = {}; r.t = t; r.u = t.n; return r end
local function meta(n)
  local seen = 0; local m = {}; m.__index = function(_, k) seen = seen + 1; return k end; m.__newindex = function() error('no') end
  local t = {}; t.a = n; setmetatable(t, m); return t.a, t.zz, seen, rawget(t, 'zz')
end
local function count(t) local c = 0; for _ in pairs(t) do c = c + 1 end return c end
local function all(n)
  assert(room(n).n == n and #room(n) == 0 and count(room(n)) == 1 and room(n) ~= room(n))
  local r = room(n); r[1] = n; r.more = 1; r.last = 2; assert(r[1] == n and r.n == n and r.more + r.last == 3 and count(r) == 4)
  local o = own(n); assert(o.a == 1 and o.b == 1 + n and o.c == n)
  assert(twice(n).a == n + 1 and count(twice(n)) == 1)
  local e = none(n); assert(e.a == nil and e.b == n and count(e) == 1); e.a = 5; assert(e.a == 5 and count(e) == 2)
  local x = mixed(n); assert(#x == 3 and x[1] == n and x[2] == n + 1 and x[3] == 7 and x.size == 2)
  local c = calls(n); assert(c.f() == c and c.g == 3 and c.h == 6)
  local u = outer(n); assert(u.up.x == n and u.x == n and u.up ~= u)
  local s = shadow(room(n)); assert(s.t.n == n and s.u == n)
  local a, z, k, w = meta(n); assert(a == n and z == 'zz' and k == 1 and w == nil)
end
for i = 1, 20000 do all(i) end
local g = {}; g.x = 1; g.y = g.x; assert(g.y == 1)
local ok, why = pcall(function() local t = {}; t.a = nil + 1 end); assert(not ok and why:find(':%d+:'))
-- Computed keys may alias. The final expression may supply holes as well as values.
local function mixedKeys(a, b, ...) return { [a] = 11, [b] = 22, ... } end
local fresh = mixedKeys('x', 'y', 1, nil, 3, false, nil, 6)
assert(fresh.x == 11 and fresh.y == 22 and fresh[1] == 1 and fresh[2] == nil)
assert(fresh[3] == 3 and fresh[4] == false and fresh[5] == nil and fresh[6] == 6)
fresh[2], fresh[5] = 2, 5
assert(#fresh == 6 and count(fresh) == 8)
local same = mixedKeys('x', 'x')
assert(same.x == 22 and count(same) == 1)
local numeric = mixedKeys(1, 2)
assert(numeric[1] == 11 and numeric[2] == 22 and #numeric == 2)
assert(not pcall(mixedKeys, nil, 'x') and not pcall(mixedKeys, 'x', 0/0))
print('ok')
