local N = tonumber(arg and arg[1]) or 0
local o={x=0} for i=1,N do o.x=(o.x+1)%65536 end print(o.x)
