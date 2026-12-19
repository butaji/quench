-- awfy primitive: x = o.inner.size: a chain of two field reads
local N = tonumber(arg and arg[1]) or 1000
local o = {inner = {size = 1}} local x
for i = 1, N do
  x = o.inner.size
end
print(x)
