-- The same fixed literal is used on both sides of a collecting call.
-- The loop changes a variable from a literal into a moving table.
local n = assert(tonumber(arg[1]))
local marker <const> = 123456789
local value = marker
local previous
for i = 1, n do
  previous = value
  value = {marker, i}
  collectgarbage()
  if i == 1 then assert(previous == marker)
  else assert(previous[1] == marker and previous[2] == i - 1) end
  assert(value[1] == marker and value[2] == i)
end
