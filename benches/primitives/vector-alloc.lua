local Vector = {}
Vector.__index = Vector

local function new(x, y, z) return setmetatable({x = x, y = y, z = z}, Vector) end
function Vector:plus(o) return new(self.x + o.x, self.y + o.y, self.z + o.z) end
function Vector:times(a) return new(self.x * a, self.y * a, self.z * a) end

local p, v = new(0.5, 1.5, 2.5), new(0.1, 0.2, 0.3)
for r = 1, tonumber(arg[1]) do p = p:plus(v):times(0.999) end
print(string.format("%d", math.floor(p.x * 1000)))
