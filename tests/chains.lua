-- Tables that send each other on for what they lack. All printed as by Lua 5.4.
local function try(f, ...) local ok, e = pcall(f, ...) print(ok, (tostring(e):gsub("^[^:]*:%d+: ", ""))) end
local a = {} setmetatable(a, {__index = a})
try(function() return a[1] end)
local b, c = {}, {} setmetatable(b, {__index = c}) setmetatable(c, {__index = b})
try(function() return b[7] end)
local d = {} setmetatable(d, {__newindex = d})
try(function() d.x = 1 end)
try(function() d[1] = 1 end)
local e, f = {}, {} setmetatable(e, {__newindex = f}) setmetatable(f, {__newindex = e})
try(function() e.x = 1 end)
local t = {} for i = 1, 1500 do t = setmetatable({}, {__index = t, __newindex = t}) end
try(function() return t.x end)
try(function() t.x = 5 return t.x end)

-- Reserved array space does not prove a key exists before its first write.
for i = 1, 200 do
  local calls = 0
  local t = setmetatable({}, {__newindex = function(t, k, x)
    calls = calls + 1
    rawset(t, k, x)
  end})
  t[1] = 42
  assert(calls == 1 and t[1] == 42)
end

-- A short call into a wider function still supplies nil in every omitted slot.
do
  local function wide(a,b,c,d,e) return (d or 0) + (e or 0) end
  local function narrow(a,b,c) return c end
  for i = 1,64 do
    assert(wide(1,2,3,4,5) == 9)
    assert(wide(1,2,3) == 0)
    assert(narrow(1,2,3,4,5) == 3)
    assert(narrow(1,2) == nil)
    if i == 32 then collectgarbage() end
  end
end

-- Replacing the callee at one site must not link the same site twice.
do
  local function a(x) return x + 1 end
  local function b(x) if x > 0 then return x - 1 end return 0 end
  for i = 1,128 do
    local f = i % 2 == 0 and a or b
    assert(f(i) == (i % 2 == 0 and i + 1 or i - 1))
    if i % 16 == 0 then collectgarbage() end
  end
end
