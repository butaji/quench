local n = tonumber(arg[1])
local function f(a, b) if a > b then return a - b end return b - a end
local s = 0 for i = 1, n do s = f(s, i) end print(s)
