local n = tonumber(arg[1])
local t = {} for i = 1, 100 do t["k" .. i] = i end local ks = {} for i = 1, 100 do ks[i] = "k" .. i end
local s = 0 for r = 1, n // 100 do for i = 1, 100 do s = s + t[ks[i]] end end print(s)
