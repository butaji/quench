local n = tonumber(arg[1])
local l for i = 1, 100 do l = {v = i, next = l} end
local s = 0 for r = 1, n // 100 do local e = l while e do s = s + e.v e = e.next end end print(s)
