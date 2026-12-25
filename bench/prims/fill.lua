local n = tonumber(arg[1])
local t = {} for i = 1, 1000 do t[i] = false end
for r = 1, n // 1000 do for i = 1, 1000 do t[i] = true end end print(t[1000])
