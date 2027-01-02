local Vector3D = {}
Vector3D.__index = Vector3D
function Vector3D.new(x, y, z) return setmetatable({x = x, y = y, z = z}, Vector3D) end
function Vector3D.add(a, b) return Vector3D.new(a.x + b.x, a.y + b.y, a.z + b.z) end
function Vector3D.scale(a, k) return Vector3D.new(a.x * k, a.y * k, a.z * k) end
function Vector3D:dot(o) return self.x * o.x + self.y * o.y + self.z * o.z end
-- AT RUN TIME
local p, v = Vector3D.new(0.5, 1.5, 2.5), Vector3D.new(0.1, 0.2, 0.3)
local sum = 0
for i = 1, tonumber(arg[1]) do
  p = Vector3D.scale(Vector3D.add(p, v), 0.999)
  sum = sum + p:dot(v)
end
print(string.format("%d", math.floor(sum)))
