local function finalized(set) return setmetatable({}, { __gc = set }) end
local function work() for i = 1, 200 do local t = {} for j = 1, 2000 do t[j] = {} end end collectgarbage() end
local function ended_block()
  local finish = false
  do local u = finalized(function() finish = true end) end
  work()
  return finish
end
local function overwritten()
  local finish = false
  local u = finalized(function() finish = true end)
  local n = 0
  repeat u = {} n = n + 1 until finish or n > 5000000
  return finish
end
local function still_used()
  local finish = false
  local u = finalized(function() finish = true end)
  work()
  return not finish and type(u) == "table"
end
assert(ended_block(), "a block that ended still holds its object")
assert(overwritten(), "an overwritten variable still holds its first object")
assert(still_used(), "an object in use was collected")
print("ok")
