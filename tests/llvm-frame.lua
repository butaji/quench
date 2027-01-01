-- Calling a Lua iterator through __pairs requires a new interpreter frame.
-- Naming debug keeps the chunk in the interpreter even in a finished image.
local debug = debug
local obj = {}
local function step(t, i)
  assert(t == obj)
  if i <= 10 then return i + 1, i + 2 end
end
setmetatable(obj, {__pairs = function(t) return step, t, 0 end})
local n = 0
for k,v in pairs(obj) do
  n = n + 1
  assert(k == n and v == n + 1)
end
assert(n == 11)
