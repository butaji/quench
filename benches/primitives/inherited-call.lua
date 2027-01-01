local Base = {}
function Base:step() return self.link end
local A = setmetatable({}, {__index = Base})
A.__index = A
local B = setmetatable({}, {__index = Base})
B.__index = B

local nodes = {}
for i = 1, 61 do
  local class = i % 2 == 1 and A or B
  nodes[i] = setmetatable({id = i}, class)
end
for i = 1, 61 do nodes[i].link = nodes[(i + 16) % 61 + 1] end

local p = nodes[1]
for _ = 1, tonumber(arg[1]) do
  for _ = 1, 64 do p = p:step() end
end
print(p.id)
