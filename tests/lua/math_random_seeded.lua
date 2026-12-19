math.randomseed(42)
print(math.random(1, 100), math.random(1, 100), math.random(0) ~= nil)
math.randomseed(0)
print(math.random(1000000), math.random(7, 9))
math.randomseed(42)
local ok = true
for i = 1, 100 do local r = math.random(); if r < 0 or r >= 1 then ok = false end end
print(ok, math.random(5, 5))
print(pcall(math.random, 5, 1))
print(pcall(math.random, 1, 2, 3))
