local N = tonumber(arg and arg[1]) or 0
local P={} P.__index=P function P.get(o) return o.a end
local s=0 for i=1,N do local o=setmetatable({a=i,b=s},P) s=(s+o:get())%65536 end print(s)
