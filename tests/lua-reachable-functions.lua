-- An escaped callback can reach a cycle through an initialized table.
local log = ""
local function entry(name, value)
  log = log .. name
  return value
end

local state = {base = entry("a", 40), spare = entry("b", 99)}
local handlers = {}
handlers.left = function(n)
  if n == 0 then return state.base end
  return handlers.right(n - 1) + 1
end
handlers.right = function(n)
  if n == 0 then return state.base end
  return handlers.left(n - 1) + 1
end
handlers.unused = function() error(state.spare) end

local function call(f) return f(2) end
assert(call(handlers.left) == 42)
state.base = 41
assert(call(handlers.right) == 43)
assert(log == "ab")
print("ok")
