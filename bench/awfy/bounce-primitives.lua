-- Diagnostic only. Each line reports CPU milliseconds for a million updates.
local n, clock = 1000000, os.clock
local function measure(name, run, expected)
  local start = clock()
  local result = run()
  local elapsed = clock() - start
  assert(result == (expected or n))
  print(name, elapsed * 1000)
end

local methods = {}
function methods:advance() self.x = self.x + self.dx end
local ball = setmetatable({x = 0, dx = 1}, {__index = methods})
local balls = {}
for i = 1, 100 do balls[i] = ball end

measure('add', function()
  local x = 0
  for i = 1, n do x = x + 1 end
  return x
end)
measure('bounds', function()
  local x, dx, hits, abs = 0, 100, 0, math.abs
  for i = 1, n do
    x = x + dx
    if x > 500 then x, dx, hits = 500, -abs(dx), hits + 1 end
    if x < 0 then x, dx, hits = 0, abs(dx), hits + 1 end
  end
  assert(x == 400 and dx == 100)
  return hits
end, 166666)
measure('random', function()
  local seed = 74755
  for i = 1, n do seed = (seed * 1309 + 13849) % 65536 end
  return seed
end, 65475)
measure('list', function()
  local x = 0
  for step = 1, n / 100 do
    for i = 1, #balls do x = x + balls[i].dx end
  end
  return x
end)
measure('fields', function()
  for i = 1, n do ball.x = ball.x + ball.dx end
  return ball.x
end)
measure('call', function()
  local advance = methods.advance
  ball.x = 0
  for i = 1, n do advance(ball) end
  return ball.x
end)
measure('method', function()
  ball.x = 0
  for i = 1, n do ball:advance() end
  return ball.x
end)
measure('allocate', function()
  local x = 0
  for i = 1, n do
    local b = {x = x, dx = 1}
    x = b.x + b.dx
  end
  return x
end)
