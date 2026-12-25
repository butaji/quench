-- Compiled as one big function: a value that the loop no longer reads must not be held by the frame, or its finalizer never runs.
local finish, u, b
local function first()
  u = setmetatable({}, {__gc = function() finish = true end})
  b = {34}
end
local function second()
  local u
  u = {setmetatable({}, {__gc = function() finish = true end})}
  assert(b[1] == 34)
  finish = false
  u = {setmetatable({}, {__gc = function() finish = true end})}
  local start = os.clock()
  repeat local i; u = {function() return i end} until finish or os.clock() - start > 5
  assert(finish, "a dead value is held by the frame")
  assert(b[1] == 34)
end
local function both() first(); second() end
both()
print("far values are let go")
