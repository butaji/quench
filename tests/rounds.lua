-- Rounds over a list of objects that change only themselves: in whatever order they are done, the same comes out. All printed as by Lua 5.4.
local abs = math.abs
local Dot = {}
local seed = 74755
local function next_number() seed = (seed * 1309 + 13849) & 65535; return seed end
function Dot.new() return setmetatable({x = next_number() % 500, y = next_number() % 500, dx = next_number() % 300 - 150, dy = next_number() % 300 - 150}, {__index = Dot}) end
function Dot:step()
  local turned = false
  self.x = self.x + self.dx
  self.y = self.y + self.dy
  if self.x > 500 then self.x = 500; self.dx = 0 - abs(self.dx); turned = true end
  if self.x < 0 then self.x = 0; self.dx = abs(self.dx); turned = true end
  if self.y > 300 then self.y = 300; self.dy = 0 - abs(self.dy); turned = true end
  if self.y < 0 then self.y = 0; self.dy = abs(self.dy); turned = true end
  return turned
end
local function run1()
  local dots, count, sum = {}, 0, 0
  for i = 1, 37 do dots[i] = Dot.new() end
  for _ = 1, 50 do
    for i = 1, #dots do
      local dot = dots[i]
      if dot:step() then count = count + 1 end
    end
  end
  for i = 1, #dots do local d = dots[i]; sum = (sum * 31 + d.x * 7 + d.y * 5 + d.dx * 3 + d.dy) % 1000003 end
  return count * 1000003 + sum
end
local function run2()
  local dots, count, sum = {}, 0, 0
  for i = 1, 16 do dots[i] = Dot.new() end
  dots[5].x = 4095
  for _ = 1, 50 do
    for i = 1, #dots do
      local dot = dots[i]
      if dot:step() then count = count + 1 end
    end
  end
  for i = 1, #dots do local d = dots[i]; sum = (sum * 31 + d.x * 7 + d.y * 5 + d.dx * 3 + d.dy) % 1000003 end
  return count * 1000003 + sum
end
local function run3()
  local dots, count, sum = {}, 0, 0
  for i = 1, 17 do dots[i] = Dot.new() end
  dots[5].x = 4096
  for _ = 1, 50 do
    for i = 1, #dots do
      local dot = dots[i]
      if dot:step() then count = count + 1 end
    end
  end
  for i = 1, #dots do local d = dots[i]; sum = (sum * 31 + d.x * 7 + d.y * 5 + d.dx * 3 + d.dy) % 1000003 end
  return count * 1000003 + sum
end
local function run4()
  local dots, count, sum = {}, 0, 0
  for i = 1, 33 do dots[i] = Dot.new() end
  dots[5].x = 70000
  for _ = 1, 3 do
    for i = 1, #dots do
      local dot = dots[i]
      if dot:step() then count = count + 1 end
    end
  end
  for i = 1, #dots do local d = dots[i]; sum = (sum * 31 + d.x * 7 + d.y * 5 + d.dx * 3 + d.dy) % 1000003 end
  return count * 1000003 + sum
end
local r = 0 for _ = 1, 3 do r = r + run1() end print(r)
r = 0 for _ = 1, 3 do r = r + run2() end print(r)
r = 0 for _ = 1, 3 do r = r + run3() end print(r)
r = 0 for _ = 1, 3 do r = r + run4() end print(r)
