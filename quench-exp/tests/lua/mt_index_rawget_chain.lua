local A = setmetatable({}, {__index = function(t, k) return "A:" .. tostring(k) end})
local B = setmetatable({}, {__index = A})
print(B.x, B[1], rawget(B, "x"))
local C = setmetatable({}, {__index = B})
C.y = "own"
print(C.y, C.z)
