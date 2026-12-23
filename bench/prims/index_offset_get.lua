-- Read successive elements with a literal offset and consume every result.
local n = tonumber(arg and arg[1]) or 1000
local t = {}
for k = 1, 1024 do t[k] = k end
local sum = 0
while n > 0 do
  local count = n < 1024 and n or 1024
  for k = 2, count + 1 do
    sum = sum + t[k - 1]
  end
  n = n - count
end
print(sum)
