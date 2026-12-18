local V = {}
V.__index = V
local function new(x) return setmetatable({x = x}, V) end
V.__add = function(a, b) return new((type(a) == "table" and a.x or a) + (type(b) == "table" and b.x or b)) end
V.__sub = function(a, b) return new(a.x - b.x) end
V.__mul = function(a, b) return new(a.x * (type(b) == "number" and b or b.x)) end
V.__div = function(a, b) return new(a.x / b.x) end
V.__mod = function(a, b) return new(a.x % b.x) end
V.__idiv = function(a, b) return new(a.x // b.x) end
V.__pow = function(a, b) return new(a.x ^ b) end
V.__unm = function(a) return new(-a.x) end
print((new(5) + new(2)).x, (1 + new(2)).x, (new(5) - new(2)).x, (new(3) * 4).x)
print((new(7) / new(2)).x, (new(7) % new(4)).x, (new(7) // new(2)).x, (new(2) ^ 3).x, (-new(9)).x)
