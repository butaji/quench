local N = tonumber(arg and arg[1]) or 0
local function f(x) return x end local s=0 for i=1,N do s=(s+f(i))%65536 end print(s)
