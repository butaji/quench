-- Field sites (obj.name reads and writes through per-site caches keyed on a table's shape): every
-- change of a table's keys or values must be seen by the next read or write of the same site.
local function show(label, ...)
  local out = {}
  for i = 1, select('#', ...) do out[i] = tostring((select(i, ...))) end
  print(label, table.concat(out, " "))
end

local function keys(t)
  local ks = {}
  for k in pairs(t) do ks[#ks + 1] = k end
  table.sort(ks)
  return table.concat(ks, ",")
end

-- 1. Objects built with the same keys in different orders: one site sees both shapes.
local function pt(order)
  local o = {}
  for _, k in ipairs(order) do o[k] = #k end
  return o
end
local a = pt({"x", "y", "z"})
local b = pt({"z", "y", "x"})
local c = pt({"y", "x", "z"})
for _, o in ipairs({a, b, c, a, b, c}) do show("order", o.x, o.y, o.z) end

-- 2. A constructor with nil fields: the nil ones are absent, the others are read correctly.
local function node(link, label)
  return {link = link, label = label, extra = nil, last = true}
end
local n1 = node(nil, "one")
local n2 = node(n1, "two")
for _, n in ipairs({n1, n2, n1}) do
  show("node", n.link and n.link.label, n.label, n.extra, n.last)
end
n1.extra = 7
show("extra", n1.extra, n2.extra)
n1.extra = nil
show("extra cleared", n1.extra, keys(n1))

-- 3. Deletion, then re-adding the same key and a different one.
local d = {p = 1, q = 2, r = 3}
show("before", d.p, d.q, d.r)
d.q = nil
show("deleted", d.p, d.q, d.r, keys(d))
d.q = 20
show("re-added", d.p, d.q, d.r, keys(d))
d.s = 30
d.q = nil
d.t = 40
show("mixed", d.p, d.q, d.s, d.t, keys(d))

-- 4. Growth past the hash capacity: every field keeps its value through the rehashes.
local big = {}
for i = 1, 60 do big["k" .. i] = i * i end
local sum = 0
for i = 1, 60 do sum = sum + big["k" .. i] end
show("big", sum, big.k1, big.k30, big.k60, big.k61)
big.k30 = nil
big.k31 = nil
show("big deleted", big.k30, big.k31, big.k32)

-- 5. rawset and rawget on shaped tables agree with field access.
local r = {alpha = 1}
rawset(r, "beta", 2)
r.gamma = 3
show("raw", rawget(r, "alpha"), r.beta, rawget(r, "gamma"), rawget(r, "delta"))
rawset(r, "alpha", nil)
show("raw deleted", r.alpha, rawget(r, "alpha"), keys(r))

-- 6. __index: an absent field goes to the metatable's table; a present one shadows it.
local Base = {kind = "base", size = 1}
local Sub = setmetatable({kind = "sub"}, {__index = Base})
local inst = setmetatable({}, {__index = Sub})
show("index", inst.kind, inst.size, inst.missing)
inst.kind = "own"
show("own shadows", inst.kind, inst.size)
inst.kind = nil
show("restored", inst.kind, inst.size)
Base.size = 99
show("base changed", inst.size, Sub.size)

-- 7. __index as a function sees the table and key.
local seen = {}
local fn = setmetatable({}, {__index = function(t, k) seen[#seen + 1] = k return k .. "!" end})
show("fn", fn.hello, fn.world, table.concat(seen, " "))
fn.hello = "set"
show("fn set", fn.hello, #seen)

-- 8. __newindex: consulted only for absent keys (and for a deleted field); a present field is
-- written directly.
local log = {}
local guarded = setmetatable({present = 1}, {__newindex = function(t, k, v)
  log[#log + 1] = k .. "=" .. tostring(v)
  rawset(t, k, v)
end})
guarded.present = 2
guarded.fresh = 3
guarded.fresh = 4
guarded.present = nil
guarded.present = 5
show("newindex", guarded.present, guarded.fresh, table.concat(log, " "))

-- 9. __newindex to another table: the write lands there while the key stays absent here.
local store = {}
local proxy = setmetatable({}, {__newindex = store})
proxy.a = 1
proxy.a = 2
show("proxy", rawget(proxy, "a"), store.a)

-- 10. Writing a field of a class table changes what method calls reach (method cache coherence
-- with field writes).
local Cls = {}
Cls.__index = Cls
function Cls.name(self) return "cls" end
local obj = setmetatable({}, Cls)
show("method", obj:name())
Cls.name = function(self) return "redefined" end
show("method redefined", obj:name())
Cls.name = nil
show("method removed", (pcall(function() return obj:name() end)))

-- 11. pairs over shaped tables: every live key once, deleted keys absent.
local p = {one = 1, two = 2, three = 3}
p.two = nil
p.four = 4
show("pairs", keys(p))
local count = 0
for k, v in pairs(p) do count = count + v end
show("pairs sum", count)

-- 12. Globals read and written through their site.
counter = 0
for _ = 1, 5 do counter = counter + 1 end
show("global", counter, _G.counter)
counter = nil
show("global deleted", counter)
