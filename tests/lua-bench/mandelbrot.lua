-- Mandelbrot set loop benchmark (Lua 5.4)
local N = tonumber(arg and arg[1]) or 400
local count = 0
local sum = 0

for y = 0, N - 1 do
  local Ci = (2.0 * y) / N - 1.0
  local byte_acc = 0
  local bit_num = 128
  for x = 0, N - 1 do
    local Cr = (2.0 * x) / N - 1.5
    local Zr, Zi, Tr, Ti = 0.0, 0.0, 0.0, 0.0
    for _ = 1, 50 do
      Zi = 2.0 * Zr * Zi + Ci
      Zr = Tr - Ti + Cr
      Ti = Zi * Zi
      Tr = Zr * Zr
      if Tr + Ti > 4.0 then
        byte_acc = byte_acc + bit_num
        break
      end
    end
    if bit_num == 1 then
      sum = (sum + byte_acc) % 1000000007
      count = count + 1
      byte_acc = 0
      bit_num = 128
    else
      bit_num = bit_num / 2
    end
  end
  if bit_num ~= 128 then
    sum = (sum + byte_acc) % 1000000007
    count = count + 1
  end
end

io.write(string.format("%d %d\n", count, sum))
