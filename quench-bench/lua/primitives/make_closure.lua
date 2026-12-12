local N = tonumber(arg and arg[1]) or 0
local function mk(i) return function() return i end end local f for i=1,N do f=mk(i) end print(f and f())
