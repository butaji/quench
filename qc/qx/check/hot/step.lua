local function sum(n) local s = 0 for i = 1, n do s = s + i end return s end
local all = 0
for k = 1, 60000 do all = all + sum(1000) end
print(all)
