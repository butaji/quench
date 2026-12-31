-- One Mandelbrot orbit per round. Coprime row and column periods sample the plane.
local sum = 0
for r = 0, tonumber(arg[1]) - 1 do
  local cr = (r % 512) / 256.0 - 1.5
  local ci = ((r % 511) * 71 % 511) / 256.0 - 1.0
  local x, y, xx, yy = 0.0, 0.0, 0.0, 0.0
  local steps = 0
  while steps < 50 do
    if xx + yy > 4.0 then break end
    y = 2.0 * x * y + ci
    x = xx - yy + cr
    xx = x * x
    yy = y * y
    steps = steps + 1
  end
  sum = sum + steps
end
print(sum)
