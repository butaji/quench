local n = tonumber(arg[1])
local function f(k) if k == 0 then return 0 end return 1 + f(k - 1) end
local s = 0 for r = 1, n // 100 do s = s + f(100) end print(s)
