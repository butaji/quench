local N = tonumber(arg and arg[1]) or 0
local P={} P.__index=P function P.new(a,b) return setmetatable({a=a,b=b,link=nil},P) end
local o for i=1,N do o=P.new(i,o) o.link=nil end print(o and o.a or 0)
