-- => 10\t4
local s = 0
for i = 1, 10 do if i == 5 then break end s = s + i end
local j = 0 while true do j = j + 1 if j > 3 then break end end
print(s, j)
