-- awfy primitive: if v == nil then x = i end: a nil test and branch on a local
local N = tonumber(arg and arg[1]) or 1000
local v = nil local x = 0
for i = 1, N do
  if v == nil then x = i end
end
print(x)
