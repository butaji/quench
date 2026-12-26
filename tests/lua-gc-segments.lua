-- Reuse a finished stack, then leave a child suspended after its parent returns.
local first = coroutine.create(function() coroutine.yield() end)
assert(coroutine.resume(first))
assert(coroutine.resume(first))
assert(coroutine.status(first) == "dead")

local child = coroutine.wrap(function()
  local held = { n = 42 }
  coroutine.yield()
  return held.n
end)
local parent = coroutine.create(child)
assert(coroutine.resume(parent))
assert(coroutine.status(parent) == "dead")
collectgarbage()
assert(child() == 42)
print("ok")
