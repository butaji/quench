-- NBody: each body in a list moves by dt times its velocity. One step: one body.
local DAYS_PER_YEAR = 365.24

local Body = {}
Body.__index = Body

function Body.new (x, y, z, vx, vy, vz)
  return setmetatable({
    x = x, y = y, z = z,
    vx = vx * DAYS_PER_YEAR,
    vy = vy * DAYS_PER_YEAR,
    vz = vz * DAYS_PER_YEAR,
  }, Body)
end

function Body:move (dt)
  self.x = self.x + dt * self.vx
  self.y = self.y + dt * self.vy
  self.z = self.z + dt * self.vz
end

local bodies = {
  Body.new(0.0, 0.0, 0.0, 0.0, 0.0, 0.0),
  Body.new(4.8414314424647209, -1.16032004402742839, -0.103622044471123109, 0.00166007664274403694, 0.00769901118419740425, -0.0000690460016972063023),
  Body.new(8.34336671824457987, 4.12479856412430479, -0.403523417114321381, -0.00276742510726862411, 0.00499852801234917238, 0.0000230417297573763929),
  Body.new(12.894369562139131, -15.1111514016986312, -0.223307578892655734, 0.00296460137564761618, 0.0023784717395948095, -0.0000296589568540237556),
  Body.new(15.3796971148509165, -25.9193146099879641, 0.179258772950371181, 0.00268067772490389322, 0.00162824170038242295, -0.000095159225451971587),
}

for _ = 1, tonumber(arg[1]) do
  for i = 1, #bodies do
    bodies[i]:move(0.01)
  end
end
local sum = 0
for i = 1, #bodies do
  sum = sum + bodies[i].x + bodies[i].y + bodies[i].z
end
print(string.format("%.17g", sum))
