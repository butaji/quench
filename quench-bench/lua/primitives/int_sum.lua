local N = tonumber(arg and arg[1]) or 0
local s=0 for i=1,N do s=(s+i)%65536 end print(s)
