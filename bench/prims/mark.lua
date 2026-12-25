local n = tonumber(arg[1])
local t = {} for i = 1, 1000 do t[i] = true end
for r = 1, n // 500 do for k = 2, 1000, 2 do t[k] = false end end print(t[2], t[3])
