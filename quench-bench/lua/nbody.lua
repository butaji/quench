-- N-body simulation with bodies stored as tables of fields.
local PI = math.pi
local SOLAR_MASS = 4 * PI * PI
local DAYS = 365.24

local seed = 42
local function rand01()
  seed = (seed * 16807) % 2147483647
  return seed / 2147483647
end

local function make_body()
  return {
    x = (rand01() - 0.5) * 10,
    y = (rand01() - 0.5) * 10,
    z = (rand01() - 0.5) * 10,
    vx = (rand01() - 0.5) * 0.01 * DAYS,
    vy = (rand01() - 0.5) * 0.01 * DAYS,
    vz = (rand01() - 0.5) * 0.01 * DAYS,
    mass = (0.5 + rand01()) * 0.001 * SOLAR_MASS,
  }
end

local bodies = {}
bodies[1] = { x = 0.0, y = 0.0, z = 0.0, vx = 0.0, vy = 0.0, vz = 0.0, mass = SOLAR_MASS }
for i = 2, 5 do
  bodies[i] = make_body()
end

-- Remove the total momentum so the centre of mass is at rest.
local px, py, pz = 0.0, 0.0, 0.0
for _, b in ipairs(bodies) do
  px = px + b.vx * b.mass
  py = py + b.vy * b.mass
  pz = pz + b.vz * b.mass
end
bodies[1].vx = -px / SOLAR_MASS
bodies[1].vy = -py / SOLAR_MASS
bodies[1].vz = -pz / SOLAR_MASS

local function energy()
  local e = 0.0
  local n = #bodies
  for i = 1, n do
    local bi = bodies[i]
    e = e + 0.5 * bi.mass * (bi.vx * bi.vx + bi.vy * bi.vy + bi.vz * bi.vz)
    for j = i + 1, n do
      local bj = bodies[j]
      local dx = bi.x - bj.x
      local dy = bi.y - bj.y
      local dz = bi.z - bj.z
      e = e - bi.mass * bj.mass / math.sqrt(dx * dx + dy * dy + dz * dz)
    end
  end
  return e
end

local function advance(dt)
  local n = #bodies
  for i = 1, n do
    local bi = bodies[i]
    for j = i + 1, n do
      local bj = bodies[j]
      local dx = bi.x - bj.x
      local dy = bi.y - bj.y
      local dz = bi.z - bj.z
      local d2 = dx * dx + dy * dy + dz * dz
      local mag = dt / (d2 * math.sqrt(d2))
      local bmass = bj.mass * mag
      bi.vx = bi.vx - dx * bmass
      bi.vy = bi.vy - dy * bmass
      bi.vz = bi.vz - dz * bmass
      local amass = bi.mass * mag
      bj.vx = bj.vx + dx * amass
      bj.vy = bj.vy + dy * amass
      bj.vz = bj.vz + dz * amass
    end
  end
  for i = 1, n do
    local b = bodies[i]
    b.x = b.x + dt * b.vx
    b.y = b.y + dt * b.vy
    b.z = b.z + dt * b.vz
  end
end

print(string.format("energy before: %.9f", energy()))
local STEPS = 500000
for _ = 1, STEPS do
  advance(0.01)
end
print(string.format("energy after %d steps: %.9f", STEPS, energy()))
