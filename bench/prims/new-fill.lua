local n = tonumber(arg[1])
local t for r = 1, n // 1000 do t = {} for i = 1, 1000 do t[i] = true end end print(#t)
