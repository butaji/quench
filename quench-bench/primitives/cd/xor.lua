local n = arg[1] and (arg[2] and 999998 or 2000000) or 0
local total = 0
for i = 1, n do total = total ~ i end
print(total)
