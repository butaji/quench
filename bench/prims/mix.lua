local n = tonumber(arg[1])
local x = 74755 for i = 1, n do x = (x * 1309 + 13849) & 65535 end print(x)
