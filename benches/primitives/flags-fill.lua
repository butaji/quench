-- Sieve: 5000 flags are made and set.
local n = 0
for r = 1, tonumber(arg[1]) do
  local flags = {n = 5000}
  for i = 1, 5000 do flags[i] = true end
  if flags[r % 5000 + 1] then n = n + 1 end
end
print(n)
