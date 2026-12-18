-- awfy primitive: x = sqrt(v): a call of a math library function through a local alias
local N = tonumber(arg and arg[1]) or 1000
local sqrt = math.sqrt
local v = 2.0 local x
for i = 1, N do
  x = sqrt(v)
end
print(x)
