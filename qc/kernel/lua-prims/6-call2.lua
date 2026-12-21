-- => 200000
local function add(a, b) return a + b end
local s = 0
for i = 1, arg[1] * 100000 do s = add(s, 2) end
print(s)
