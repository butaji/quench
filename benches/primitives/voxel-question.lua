-- CD: does the way of an aircraft touch a cell of the grid? 64 ways, 9 cells around each start.
local MIN, MAX, SIZE, RADIUS = 0.0, 1000.0, 2.0, 1.0
local Point = {}
local function point(x, y) return setmetatable({x = x, y = y}, {__index = Point}) end
local function touches(voxel, motion)
  if voxel.x > MAX or voxel.x < MIN or voxel.y > MAX or voxel.y < MIN then return false end
  local init, fin = motion.one, motion.two
  local v_s, r = SIZE, RADIUS / 2.0
  local v_x, x0, xv = voxel.x, init.x, fin.x - init.x
  local v_y, y0, yv = voxel.y, init.y, fin.y - init.y
  local low_x, high_x = (v_x - r - x0) / xv, (v_x + v_s + r - x0) / xv
  if xv < 0.0 then low_x, high_x = high_x, low_x end
  local low_y, high_y = (v_y - r - y0) / yv, (v_y + v_s + r - y0) / yv
  if yv < 0.0 then low_y, high_y = high_y, low_y end
  return (((xv == 0.0 and v_x <= x0 + r and x0 - r <= v_x + v_s) or
           (low_x <= 1.0 and 1.0 <= high_x) or (low_x <= 0.0 and 0.0 <= high_x) or (0.0 <= low_x and high_x <= 1.0)) and
          ((yv == 0.0 and v_y <= y0 + r and y0 - r <= v_y + v_s) or
           (low_y <= 1.0 and 1.0 <= high_y) or (low_y <= 0.0 and 0.0 <= high_y) or (0.0 <= low_y and high_y <= 1.0)) and
          (xv == 0.0 or yv == 0.0 or (low_y <= high_x and high_x <= high_y) or (low_y <= low_x and low_x <= high_y) or
           (low_x <= low_y and high_y <= high_x)))
end
-- AT RUN TIME
local motions, voxels = {}, {}
for i = 1, 64 do
  local x, y = 20.0 + i * 13 % 900, 20.0 + i * 29 % 900
  motions[i] = {one = point(x, y), two = point(x + (i % 7 - 3) * 1.5, y + (i % 5 - 2) * 2.5)}
  for k = 0, 8 do voxels[i * 9 - 8 + k] = point(x - x % 2 + (k % 3 - 1) * 2, y - y % 2 + ((k - k % 3) / 3 - 1) * 2) end
end
local n = 0
for r = 1, tonumber(arg[1]) do
  for i = 1, 64 do
    local m = motions[i]
    for k = i * 9 - 8, i * 9 do if touches(voxels[k], m) then n = n + 1 end end
  end
end
print(n)
