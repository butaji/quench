-- Write a non-nil literal to successive offsets, then observe the table.
local n = tonumber(arg and arg[1]) or 1000
local t = {}
for k = 1, 1024 do t[k] = true end
while n > 0 do
  local count = n < 1024 and n or 1024
  for k = 2, count + 1 do
    t[k - 1] = false
  end
  n = n - count
end
local changed = 0
for k = 1, 1024 do
  if t[k] == false then changed = changed + 1 end
end
print(changed)
