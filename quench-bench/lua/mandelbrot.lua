-- Count grid points that lie inside the Mandelbrot set.
local SIZE = 800
local MAX_ITER = 100
local inside = 0

for py = 0, SIZE - 1 do
  local ci = -1.25 + 2.5 * py / (SIZE - 1)
  for px = 0, SIZE - 1 do
    local cr = -2.0 + 2.5 * px / (SIZE - 1)
    local zr, zi = 0.0, 0.0
    local iter = 0
    while iter < MAX_ITER and zr * zr + zi * zi <= 4.0 do
      zr, zi = zr * zr - zi * zi + cr, 2.0 * zr * zi + ci
      iter = iter + 1
    end
    if iter == MAX_ITER then
      inside = inside + 1
    end
  end
end

print("grid = " .. SIZE .. "x" .. SIZE)
print("max iterations = " .. MAX_ITER)
print("points inside = " .. inside)
print(string.format("inside fraction = %.9f", inside / (SIZE * SIZE)))
