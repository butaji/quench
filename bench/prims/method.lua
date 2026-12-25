local n = tonumber(arg[1])
local C = {} C.__index = C function C:add(v) self.x = self.x + v return self end
local o = setmetatable({x = 0}, C) for i = 1, n do o:add(i) end print(o.x)
