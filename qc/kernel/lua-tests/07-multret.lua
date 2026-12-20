-- => 1\t2\tnil\n1
local function two() return 1, 2 end
local a, b, c = two()
print(a, b, c)
print((two()))
