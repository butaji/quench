-- Grow an explicitly sized Vector and copy its prior dense storage on each resize.
local sum = 0
for round = 1, tonumber(arg[1]) do
  local storage, capacity, last = {n = 10}, 10, 1
  for i = 1, 1000 do
    if last > capacity then
      local larger = {n = 2 * capacity}
      for j = 1, capacity do larger[j] = storage[j] end
      storage, capacity = larger, 2 * capacity
    end
    storage[last] = i
    last = last + 1
  end
  for i = 1, last - 1 do sum = sum + storage[i] end
end
print(sum)
