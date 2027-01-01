local n = tonumber(arg[1])
local Body = {}
local bodies = {}
for i = 1, 8 do
  bodies[i] = setmetatable({
    x = (2 * i + 1) / 16,
    mass = (9 + 2 * i) / 32,
    v = (2 * i + 1) / 32,
  }, {__index = Body})
end
bodies[9] = bodies[1]
local function sweep(b, mag)
  for i = 1, 8 do
    local a, p = b[i], b[i + 1]
    local dx = a.x - p.x
    a.v = a.v - dx * p.mass * mag
    p.v = p.v + dx * a.mass * mag
  end
end
for _ = 1, n do sweep(bodies, 0.5) end
local sum = 0
for i = 1, 8 do sum = sum + i * 512 * bodies[i].v end
print(string.format("%.0f", sum))
