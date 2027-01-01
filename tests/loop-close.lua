-- Both bytes must reach the accumulator. Closing the local reads and
-- changes the captured result after the numeric loop.
local x = 42500
local wire = "0;"
local fields = tonumber(arg[2] or "4846")
local v = 0
for j = 1, #wire do
  local c = wire:byte(j)
  fields = (fields * 99 + v + c) & 65535
  if c == 59 then x = fields & 65535 end
end
local mod <const>, active = 2, false
local function finish(t) x = x + 1 end
do
  local item <close> = setmetatable({v=mod}, {__close=finish})
end
print(x)
