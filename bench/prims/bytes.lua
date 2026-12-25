local n = tonumber(arg[1])
local a = string.rep("abcdefghij", 100) local s = 0 for r = 1, n // 1000 do for i = 1, #a do s = s + string.byte(a, i) end end print(s)
