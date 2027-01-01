-- Advance the first/last indexes while keeping a bounded Vector span.
local sum = 0
for round = 1, tonumber(arg[1]) do
  local v = {first_idx = 1, last_idx = 1}
  for i = 1, 1000 do
    if v.last_idx - v.first_idx < 32 then
      v.last_idx = v.last_idx + 1
    else
      v.first_idx = v.first_idx + 1
    end
    sum = sum + 3 * v.first_idx + v.last_idx
  end
end
print(sum)
