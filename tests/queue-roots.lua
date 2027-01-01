-- A while loop can leave before its first iteration. The queue head from
-- that path must not stay on the value stack after the head has advanced.
local n = tonumber(arg[1])
if n <= 0 then return end
local first = {}
local last = first
local weak = setmetatable({first}, {__mode = "v"})
local i = 0
while i < n do
  i = i + 1
  last.next = {i}
  last = last.next
  if i > 16 then first = first.next end
  if i == n - 1 then
    collectgarbage()
    collectgarbage()
    assert(weak[1] == nil)
  end
end
assert(first[1] == n - 16 and last[1] == n)
