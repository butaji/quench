local Ball = {}
Ball.__index = Ball

function Ball:step()
  local xl, yl, bounced = 500, 500, false
  self.x = self.x + self.vx
  self.y = self.y + self.vy
  if self.x > xl then self.x = xl self.vx = 0 - math.abs(self.vx) bounced = true end
  if self.x < 0 then self.x = 0 self.vx = math.abs(self.vx) bounced = true end
  if self.y > yl then self.y = yl self.vy = 0 - math.abs(self.vy) bounced = true end
  if self.y < 0 then self.y = 0 self.vy = math.abs(self.vy) bounced = true end
  return bounced
end

local balls, sum = {}, 0
for i = 1, 100 do
  balls[i] = setmetatable({x = i * 37 % 500, y = i * 91 % 500, vx = i * 53 % 300 - 150, vy = i * 71 % 300 - 150}, Ball)
end
for r = 1, tonumber(arg[1]) do
  for i = 1, 100 do
    if balls[i]:step() then sum = sum + 1 end
  end
end
print(sum)
