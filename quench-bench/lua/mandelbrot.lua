-- Mandelbrot checksum
local function mandelbrot(N)
  local sum = 0
  local inv = 2.0 / N
  for y = 0, N - 1 do
    local ci = y * inv - 1.0
    local bits = 0
    local bitnum = 0
    for x = 0, N - 1 do
      local cr = x * inv - 1.5
      local zr, zi = 0.0, 0.0
      local tr, ti = 0.0, 0.0
      local iter = 0
      while iter < 50 and tr + ti <= 4.0 do
        zi = 2.0 * zr * zi + ci
        zr = tr - ti + cr
        tr = zr * zr
        ti = zi * zi
        iter = iter + 1
      end
      bits = bits * 2
      if tr + ti <= 4.0 then
        bits = bits + 1
      end
      bitnum = bitnum + 1
      if bitnum == 8 then
        sum = sum + bits
        bits = 0
        bitnum = 0
      elseif x == N - 1 then
        bits = bits * (2 ^ (8 - bitnum))
        sum = sum + bits
        bits = 0
        bitnum = 0
      end
    end
  end
  return sum
end

print(math.floor(mandelbrot(250)))
