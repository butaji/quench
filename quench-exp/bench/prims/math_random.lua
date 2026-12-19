-- math.random(lo, up): a call of the generator through a local alias, with a fixed seed
local N = tonumber(arg and arg[1]) or 1000
local random = math.random
math.randomseed(42)
local x
for i = 1, N do
  x = random(1, 100)
end
print(x)
