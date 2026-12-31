local bodies = {}
for i = 1, 5 do
  bodies[i] = {x = i * 1.7, y = i * i * 0.9, z = i * 0.3 - 1.1, vx = 0.0, vy = 0.0, vz = 0.0, mass = i * 0.01}
end

local function advance()
  for i = 1, 5 do
    local a = bodies[i]
    for j = i + 1, 5 do
      local b = bodies[j]
      local dx, dy, dz = a.x - b.x, a.y - b.y, a.z - b.z
      local d = dx * dx + dy * dy + dz * dz
      local mag = 0.0001 / (d * math.sqrt(d))
      a.vx = a.vx - dx * b.mass * mag
      a.vy = a.vy - dy * b.mass * mag
      a.vz = a.vz - dz * b.mass * mag
      b.vx = b.vx + dx * a.mass * mag
      b.vy = b.vy + dy * a.mass * mag
      b.vz = b.vz + dz * a.mass * mag
    end
  end
end

for r = 1, tonumber(arg[1]) do advance() end
print(string.format("%d", math.floor(bodies[1].vx * 1e6)))
