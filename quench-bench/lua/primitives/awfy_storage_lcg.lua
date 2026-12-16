-- AWFY Storage/Bounce primitive: masked LCG step as a method that stores its state in self, bit ops via a function value.
local n = tonumber(arg and arg[1]) or 6000000
local band
if _VERSION < 'Lua 5.3' then
    band = bit.band
else
    band = assert(load('return function (a, b) return a & b end'))()
end
local Random = {}
Random.__index = Random
function Random:next()
    self.seed = band(self.seed * 1309 + 13849, 65535)
    return self.seed
end
local r = setmetatable({seed = 74755}, Random)
local sum = 0
for _ = 1, n do
    sum = (sum + r:next()) % 1000000007
end
print(sum)
