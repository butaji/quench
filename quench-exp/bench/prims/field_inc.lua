-- towers primitive: self.n = self.n + 1: a field read, an integer add and a field write
local N = tonumber(arg and arg[1]) or 1000
local o = {n = 0}
for i = 1, N do
  o.n = o.n + 1
end
print(o.n)
