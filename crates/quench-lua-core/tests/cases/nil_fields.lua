-- Nil field reads and tombstone writes through per-site caches: a site that filled while a field
-- was nil or a tombstone must see later changes to the metatable chain and to the field.
local function show(label, ...)
  local out = {}
  for i = 1, select('#', ...) do out[i] = tostring((select(i, ...))) end
  print(label, table.concat(out, " "))
end

-- 1. A nil read caches the absent answer; __index added later must be seen.
local M = {}
local function read(o) return o.val end
local o = setmetatable({a = 1, val = nil}, M)
for i = 1, 3 do show("nil read " .. i, read(o)) end
M.__index = {val = "from-index"}
show("after __index", read(o), read(o))
M.__index = nil
show("after __index removed", read(o))
M.__index = function(t, k) return "fn:" .. k end
show("after __index fn", read(o))
M.__index = {val = "again"}
show("after __index table again", read(o))

-- 2. A nil field becomes non-nil in the object itself.
local p = {a = 1, val = nil}
local function rp(t) return t.val end
show("p nil", rp(p), rp(p))
p.val = "now"
show("p set", rp(p))
p.val = nil
show("p cleared", rp(p))

-- 3. A nil field read through a chain: the middle table's version must invalidate it.
local base = {}
local mid = setmetatable({}, {__index = base})
local leaf = setmetatable({x = 1}, {__index = mid})
local function rl(t) return t.item end
show("chain nil", rl(leaf), rl(leaf))
base.item = "deep"
show("chain deep", rl(leaf))
mid.item = "mid"
show("chain mid", rl(leaf))
mid.item = nil
show("chain mid cleared", rl(leaf))
base.item = nil
show("chain all cleared", rl(leaf))

-- 4. Metatable swap: the same shape with another metatable.
local m1 = {__index = {f = "m1"}}
local m2 = {__index = {f = "m2"}}
local s1 = setmetatable({g = 1}, m1)
local s2 = setmetatable({g = 2}, m2)
local function rf(t) return t.f end
for _, t in ipairs({s1, s2, s1, s2}) do show("swap", rf(t)) end
setmetatable(s1, m2)
show("swap s1 now m2", rf(s1), rf(s2))
setmetatable(s2, nil)
show("swap s2 bare", rf(s2))

-- 5. Tombstone write: __newindex added after the site filled must run.
local log = {}
local W = {}
local obj = setmetatable({k = 1}, W)
local function wk(t, v) t.k = v end
obj.k = nil
wk(obj, 2)
show("tomb plain", rawget(obj, "k"))
W.__newindex = function(t, key, v) log[#log + 1] = key .. "=" .. tostring(v) end
wk(obj, nil)
wk(obj, 3)
obj.k = nil
wk(obj, 4)
show("tomb newindex", rawget(obj, "k"), table.concat(log, " "))
W.__newindex = nil
wk(obj, 5)
show("tomb removed", rawget(obj, "k"))

-- 6. __newindex added to the metatable of a tombstone-holding object: the next tombstone write runs it.
local W2 = {}
local obj2 = setmetatable({j = 1}, W2)
local function wj(t, v) t.j = v end
obj2.j = nil
local hits = 0
W2.__newindex = function(t, key, v) hits = hits + 1 rawset(t, key, v) end
wj(obj2, 7)
show("tomb2 newindex", rawget(obj2, "j"), hits)
obj2.j = nil
wj(obj2, 8)
show("tomb2 again", rawget(obj2, "j"), hits)

-- 7. Tombstone write after the metatable is swapped to one with __newindex.
local A = {}
local B = {__newindex = function(t, key, v) rawset(t, key, "B:" .. tostring(v)) end}
local obj3 = setmetatable({q = 1}, A)
local function wq(t, v) t.q = v end
obj3.q = nil
wq(obj3, "a")
show("swap-write before", rawget(obj3, "q"))
setmetatable(obj3, B)
obj3.q = nil
wq(obj3, "b")
show("swap-write after", rawget(obj3, "q"))
setmetatable(obj3, A)
obj3.q = nil
wq(obj3, "c")
show("swap-write back", rawget(obj3, "q"))

-- 8. A table without a metatable: a tombstone write stays a plain store.
local plain = {r = 1}
local function wr(t, v) t.r = v end
plain.r = nil
wr(plain, 9)
show("plain tomb", plain.r)
