-- AWFY NBody primitive: all-pairs float updates of field values on five records, with a square root per pair.
local steps = tonumber(arg and arg[1]) or 200000
local bodies = {}
for i = 1, 5 do
    bodies[i] = {x = i * 1.5, y = i * -0.75, z = i * 0.25, vx = 0.01 * i, vy = -0.02 * i, vz = 0.003 * i, mass = 1.0 + i * 0.5}
end
local sqrt = math.sqrt
local dt = 0.01
for _ = 1, steps do
    for i = 1, 5 do
        local a = bodies[i]
        for j = i + 1, 5 do
            local b = bodies[j]
            local dx, dy, dz = a.x - b.x, a.y - b.y, a.z - b.z
            local d2 = dx * dx + dy * dy + dz * dz
            local mag = dt / (d2 * sqrt(d2))
            a.vx = a.vx - dx * b.mass * mag
            a.vy = a.vy - dy * b.mass * mag
            a.vz = a.vz - dz * b.mass * mag
            b.vx = b.vx + dx * a.mass * mag
            b.vy = b.vy + dy * a.mass * mag
            b.vz = b.vz + dz * a.mass * mag
        end
    end
    for i = 1, 5 do
        local b = bodies[i]
        b.x = b.x + dt * b.vx
        b.y = b.y + dt * b.vy
        b.z = b.z + dt * b.vz
    end
end
local e = 0.0
for i = 1, 5 do e = e + bodies[i].x + bodies[i].y + bodies[i].z end
print(string.format("%.6f", e))
