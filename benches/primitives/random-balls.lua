-- Bounce: a 16-bit random generator fills 100 balls into a list. One step: one ball, four numbers from the generator.
-- As in hash-buckets: the bit operator where the language has it, LuaJIT's library where not.
local band
if bit then
  band = bit.band
else
  band = load("--[[band]] return function (a, b) return a & b end")()
end

local Random = {}
Random.__index = Random

function Random.new ()
  return setmetatable({seed = 74755}, Random)
end

function Random:next ()
  self.seed = band((self.seed * 1309) + 13849, 65535)
  return self.seed
end

local Ball = {}
Ball.__index = Ball

function Ball.new (random)
  return setmetatable({
    x = random:next() % 500,
    y = random:next() % 500,
    x_vel = (random:next() % 300) - 150,
    y_vel = (random:next() % 300) - 150,
  }, Ball)
end

local sum = 0
for _ = 1, tonumber(arg[1]) do
  local random = Random.new()
  local balls = {}
  for i = 1, 100 do
    local ball = Ball.new(random)
    balls[i] = ball
    sum = sum + ball.x + ball.y + ball.x_vel + ball.y_vel
  end
end
print(sum)
