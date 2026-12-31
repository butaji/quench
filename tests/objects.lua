-- Objects of known classes: what stands in front of their fields, who they are, and where their methods are. All printed as by Lua 5.4.
local function class(base) local c = {} c.__index = c return setmetatable(c, base) end
local A, B = class(), class()
local C = class(B)
function A.new(x) return setmetatable({a = x}, A) end
function B.new(x) return setmetatable({b = x, a = nil}, B) end
function C.new(x) return setmetatable({c = x, b = x < 3, d = 0.5}, C) end
function A:go(n) return self.a + n end
function B:go(n) return n end
function C:go(n) self.d = self.d + n return self.d end
A.kind, B.kind = "one", "two"
function A:later() return "a" end
function B:later() return "b" end
local new = {A.new, B.new, C.new}
local size = #arg + 11999

-- three classes at one call, one of them with what it inherits
local sum, kinds = 0, {one = 0, two = 0}
for i = 1, size do
  local o = new[i % 3 + 1](i)
  sum = sum + o:go(1)
  kinds[o.kind] = kinds[o.kind] + 1
end
print(sum, kinds.one, kinds.two)

-- a method that changes, and one that some lack
local said = ""
for i = 1, 6 do
  if i == 4 then function A:later() return "A" end end
  local o = new[i % 3 + 1](i)
  said = said .. o:later() .. (o.none and "?" or "-")
end
print(said)

-- their length, as keys, by whole numbers, by all their names
local keep, seen = {}, {}
for i = 1, size do
  local o = A.new(i)
  if i % 100 == 0 then keep[#keep + 1] = o seen[o] = i end
end
local n, m = 0, 0
for i, o in ipairs(keep) do n = n + #o + seen[o] - o.a if o[1] == nil then m = m + 1 end end
print(n, m, #keep)
for k, v in pairs(B.new(7)) do print(k, v) end

-- alive over many collections, and changed meanwhile
local first
for i = 1, 40 * size do local o = C.new(i) o.b = first if i % 1000 == 1 then first = o end end
n = 0
while first do n = n + first.c first = first.b end
print(n)
print(rawequal(keep[1], keep[1]), keep[1] == keep[2], getmetatable(keep[3]) == A, rawlen(keep[1]), rawget(keep[1], "go"))

-- distinct constructor elements vs aliased elements (linear freshness)
local function mk(x) return {v = x} end
local t = {mk(1), mk(2)}
t[1].v = t[1].v + 10
t[2].v = t[2].v + 20
local b = mk(1)
local u = {b, b}
u[1].v = 5
u[2].v = 9
local g = mk(1)
local function same() return g end
local w = {same(), same()}
w[1].v = 3
w[2].v = 7
print(t[1].v, t[2].v, u[1].v, w[1].v)

-- The first write survives if the second element can observe it.
local function observe(t)
  t[1].v = 5
  local seen = t[2].v
  t[1].v = 9
  return seen
end
local a = {{v=1},{v=2}}
for i=1,32 do assert(observe(a)==2) end
local alias = a
alias[2] = a[1]
local x = {v=4}
print(observe(a),observe({x,x}),observe({{v=1},{v=8}}))

-- What is known of an object since its birth ends when its first word changes: it grows, gets fields or a metatable.
local meta = {__index = function(_, k) return k end}
local function born(i)
  local t = {i, i + 1}
  for k = 3, 12 do t[k] = i + k end
  local size = #t
  t.x = i t.y = 2 t.z = 3 t.u = 4 t.v = 5
  local s = {}
  s[1] = i
  local before = rawget(s, "none")
  setmetatable(s, meta)
  return size + t.y + t.v + #s, before, s.none, t[12] - i, getmetatable(s) == meta, getmetatable(t)
end
local sum, before, none, last, has, no = 0
for i = 1, 3000 do
  local n
  n, before, none, last, has, no = born(i)
  sum = sum + n
end
print(sum, before, none, last, has, no)
do

-- Lists that hold only truth values, written out.
local n = #arg > 99 and 1 or 0
local function pair(d) if d == 0 then return {false, true, false} end return {{}, {}} end
local t = pair(n) print(t[1], t[2], t[3], #t)
local u = {true, false} print(u[1 + n], u[2 + n], u[3 + n]) u[2 + n] = true print(u[2], u[1] and "yes" or "no")
local function tree(d) if d == 0 then return {false, false} end return {tree(d - 1), tree(d - 1)} end
local function counted(t) if t[1] then return 1 + counted(t[1]) + counted(t[2]) end return 1 end
print(counted(tree(n + 14)))
end
