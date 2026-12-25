local n = tonumber(arg[1])
local t = {} for i = 1, 1000 do t[i] = i % 3 == 0 end
local c = 0 for r = 1, n // 1000 do for i = 1, #t do if t[i] then c = c + 1 end end end print(c)
