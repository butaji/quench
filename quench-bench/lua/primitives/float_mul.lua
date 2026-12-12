local N = tonumber(arg and arg[1]) or 0
local s=1.5 for i=1,N do s=s*1.0000001 end print(s>0)
