-- awfy primitive: t = {n = 4} then four array writes: allocation of a sized array with a length field
local N = tonumber(arg and arg[1]) or 1000
local x
for i = 1, N do
  local t = {n = 4}
  t[1] = i t[2] = i t[3] = i t[4] = i
  x = t
end
print(x[4])
