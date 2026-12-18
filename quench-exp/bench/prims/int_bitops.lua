-- awfy primitive: seed = band(seed * 1309 + 13849, 65535): an integer multiply-add masked by a bit-and function
local N = tonumber(arg and arg[1]) or 1000
local band
if _VERSION < 'Lua 5.3' then
  band = bit.band
else
  band = assert(load('return function (a, b) return a & b end'))()
end
local seed = 74755
for i = 1, N do
  seed = band(seed * 1309 + 13849, 65535)
end
print(seed)
