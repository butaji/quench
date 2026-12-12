local N = tonumber(arg and arg[1]) or 0
local C={} C.__index=C function C.get(self) return self.v end local o=setmetatable({v=1},C) local s=0 for i=1,N do s=s+o:get() end print(s)
