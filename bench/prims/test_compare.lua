-- towers primitive: top and disk.size >= top.size: a truth test, two field reads and a compare
local N = tonumber(arg and arg[1]) or 1000
local a = {size = 1} local b = {size = 2} local c = 0
for i = 1, N do
  if b and a.size >= b.size then c = c + 1 end
end
print(c)
