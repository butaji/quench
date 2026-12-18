-- towers primitive: a recursive Lua function call with three arguments and an integer test
local N = tonumber(arg and arg[1]) or 1000
local function f(n, a, b) if n == 0 then return 0 end return f(n - 1, b, a) end
local s = 0
for i = 1, N do s = s + f(10, 1, 2) end
print(s)
