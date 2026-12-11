-- Table operations, metatables, pairs/ipairs, string hashing (Lua 5.4)
local N = tonumber(arg and arg[1]) or 200000

local mt = {}
mt.__index = mt
function mt:bump(delta)
  self.v = self.v + delta
  return self.v
end

local acc = 0
local objs = {}
for i = 1, 64 do
  objs[i] = setmetatable({ v = i }, mt)
end

for i = 1, N do
  local obj = objs[(i % 64) + 1]
  acc = acc + obj:bump(1)
end

local dict = {}
for i = 1, 1000 do
  local k = "k" .. (i % 200)
  dict[k] = (dict[k] or 0) + i
end

local psum = 0
for i = 1, 200 do
  for _, v in pairs(dict) do
    psum = psum + v
  end
end

io.write(string.format("%d %d\n", acc, psum))
