local sum = 0
for r = 1, tonumber(arg[1]) do
  local list = {}
  for i = 1, 1000 do list[#list + 1] = i end
  for i = 1, #list do sum = sum + list[i] end
end
print(string.format("%d", sum))
