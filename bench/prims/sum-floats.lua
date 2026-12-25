local n = tonumber(arg[1])
local t = {} for i = 1, 1000 do t[i] = i + 0.5 end
local s = 0.0 for r = 1, n // 1000 do for i = 1, #t do s = s + t[i] end end print(s)
