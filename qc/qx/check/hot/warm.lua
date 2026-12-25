local Counter = {}
Counter.__index = Counter
function Counter.new() return setmetatable({v = 0, n = 0}, Counter) end
function Counter:add(k) self.v = self.v + k self.n = self.n + 1 return self.n end
local function run(rounds)
  local c = Counter.new()
  for r = 1, rounds do
    for i = 1, 1000 do c:add(i % 3) end
  end
  return c.v
end
print(run(48000) == 48000000 and "ok" or "wrong")
