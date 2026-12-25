local n = tonumber(arg[1])
local c = 0 for r = 1, n // 1000 do local t = {} for i = 1, 1000 do t[#t + 1] = i end c = c + #t end print(c)
