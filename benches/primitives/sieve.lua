local sum = 0
for r = 0, tonumber(arg[1]) - 1 do
  local flags, last = {}, 5000 - r % 64
  for i = 2, last do flags[i] = true end
  for i = 2, last do
    if flags[i] then
      sum = sum + 1
      local k = i + i
      while k <= last do
        flags[k] = false
        k = k + i
      end
    end
  end
end
print(sum)
