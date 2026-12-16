local N = tonumber(arg and arg[1]) or 0
local table = {}
for i = 0,255 do table["key" .. i] = 0 end
local sum = 0
for i = 1,N do
  local key = "key" .. (i % 256)
  table[key] = i
  sum = (sum + table[key]) % 65536
end
print(sum)
