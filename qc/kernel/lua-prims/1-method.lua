-- => 100000
local C = {}
C.__index = C
function C.get(self) return self.v end
local o = setmetatable({v = 1}, C)
local s = 0
for i = 1, arg[1] * 100000 do s = s + o:get() end
print(s)
