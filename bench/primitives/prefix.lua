local text, needle = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaabaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaac", "aaaaaaaaaaaaaaab"
local sum = 0
for r = 0, tonumber(arg[1]) - 1 do
  local at = string.find(text, needle, r % 96 + 1, true)
  if at then sum = sum + at end
end
print(sum)
