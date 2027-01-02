-- Sieve: each flag of a list is asked, and the numbers of those still set are added. One step: one flag.
local flags = {}
for i = 1, 5000 do flags[i] = true end
for i = 2, 70 do
  for k = i + i, 5000, i do flags[k] = false end
end
local sum = 0
for r = 1, tonumber(arg[1]) do
  flags[r % 5000 + 1] = r % 3 == 0
  for i = 1, 5000 do
    if flags[i] then sum = sum + i end
  end
end
print(sum)
