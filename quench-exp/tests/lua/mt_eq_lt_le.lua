local function E(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end

local mt = {}
mt.__eq = function(a, b) return a.v == b.v end
mt.__lt = function(a, b) return a.v < b.v end
mt.__le = function(a, b) return a.v <= b.v end
local A = setmetatable({v = 1}, mt)
local B = setmetatable({v = 1}, mt)
local C = setmetatable({v = 2}, mt)
print(A == B, A ~= C, A == 1, A < C, C <= A, A >= B, C > A)
print(E(select(2, pcall(function() return A < 1 end))))
