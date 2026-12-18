-- towers primitive: self.piles[pile]: a field read then an array read
local N = tonumber(arg and arg[1]) or 1000
local o = {piles = {1, 2, 3}} local x local p = 2
for i = 1, N do
  x = o.piles[p]
end
print(x)
