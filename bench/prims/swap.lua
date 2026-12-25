local n = tonumber(arg[1])
local t = {} for i = 1, 1000 do t[i] = i end
for r = 1, n // 999 do for i = 1, 999 do local a = t[i] t[i] = t[i + 1] t[i + 1] = a end end print(t[1], t[1000])
