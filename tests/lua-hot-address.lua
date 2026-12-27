require "tests.lib.rest" local Box = {}
Box.__index = Box
local function maker(k) return function(self) return self.n + k end end
local function other(k) return function(self) return self.n - k end end
local function alone()
  local many, apart = {}, {}
  for i = 1, 200 do
    apart[i] = ("x"):rep(i)
    many[i] = maker(1)
  end
  for i = 100, 200 do
    if tonumber((tostring(many[i]):sub(11))) % 64 == 0 then return many[i] end
  end
end
local function sum(box, times)
  local s = 0
  for i = 1, times do s = s + box:step() % 7 end
  return s
end
local function again(place, pad)
  collectgarbage()
  local hold = {}
  for i = 1, pad do hold[i] = i + 0.5 end
  for i = 1, 60000 do
    local f = other(3)
    hold[i] = f
    if tostring(f) == place then return f end
  end
end
local box = setmetatable({n = 10}, Box)
Box.step = alone()
for round = 1, 120 do assert(sum(box, 100000) == 4 * 100000) end
local place = tostring(Box.step)
Box.step = nil
for pad = 0, 60 do
  Box.step = again(place, pad)
  if Box.step then assert(sum(box, 1) == 0, "an old body ran for a new function") end
  Box.step = nil
end
print("hot address ok")
