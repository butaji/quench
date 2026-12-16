local N = tonumber(arg and arg[1]) or 0
local C={} C.__index=C function C:tick(x) self.count=(self.count+x)%65536 return self end
local o=setmetatable({count=0},C) for i=1,N do o:tick(i) end print(o.count)
