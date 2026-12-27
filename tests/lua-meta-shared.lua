-- Objects given {__index = Class} behave as if each had a metatable of its own.
local bad = 0
local function is(name, got, want)
  if got ~= want then bad = bad + 1; print("wrong", name, got, want) end
end
local A = {}; function A.hi(o) return "A" .. o.n end
local B = {}; function B.hi(o) return "B" .. o.n end
local function new(n) local o = {n = n}; return setmetatable(o, {__index = A}) end
local function put(o, C) setmetatable(o, {__index = C}) return o end
for round = 1, 3000 do
  local a, b = new(1), new(2)
  is("method", a:hi() .. b:hi(), "A1A2")
  local ma, mb = getmetatable(a), getmetatable(b)
  is("own", ma == mb, false)
  is("same", getmetatable(a), ma)
  is("index", ma.__index, A)
  is("bare", getmetatable(ma), nil)
  ma.__add = function() return 7 end
  is("event", a + 1, 7)
  is("no event", (pcall(function() return b + 1 end)), false)
  is("fresh", rawget(getmetatable(new(3)), "__add"), nil)
  is("moved", put(a, B):hi(), "B1")
  is("debug", debug.getmetatable(b).__index, A)
  local c = put({n = 5}, nil)
  is("nil class", c.hi, nil)
  is("nil table", next(getmetatable(c)), nil)
  local d = put({n = 5}, function(t, k) return k .. "!" end)
  is("function", d.hey, "hey!")
end
local x, y = new(1), new(2)
getmetatable(x).__index = B
is("reindex", x:hi() .. y:hi() .. new(3):hi(), "B1A2A3")
local p = setmetatable({}, {__metatable = "no"})
is("protected", (pcall(put, p, A)), false)
is("shut", getmetatable(p), "no")
is("not a table", select(2, pcall(function() return setmetatable(1, {__index = A}) end)):match("bad argument #1") ~= nil, true)
local real, seen = setmetatable, 0
function setmetatable(t, m) seen = seen + 1; return real(t, m) end
for i = 1, 100 do is("redefined", new(i):hi(), "A" .. i) end
is("called", seen, 100)
setmetatable = nil
is("missing", (pcall(new, 1)), false)
setmetatable = real
is("back", new(4):hi(), "A4")
print(bad == 0 and "ok" or "bad")
