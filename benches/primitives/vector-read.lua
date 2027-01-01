-- Read every dense Vector storage element once per round.
local storage = {}
for i = 1, 1000 do storage[i] = i end
local sum = 0
for round = 1, tonumber(arg[1]) do
  for i = 1, 1000 do sum = sum + storage[i] end
end
print(sum)
