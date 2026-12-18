-- JetStream lazy-collections' step: a coroutine resumed once per value by a generic for.
local N = tonumber(arg and arg[1]) or 0
local function range(n)
  return coroutine.wrap(function()
    for i = 0, n - 1 do coroutine.yield(i) end
  end)
end
local total = 0
for v in range(N) do total = total + v end
print(total)
