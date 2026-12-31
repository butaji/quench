-- Mandelbrot: escape bits shifted into bytes, the bytes summed, row by row of 60 bits. One step: one bit. The bits are made once, before the rounds.
local SIZE = 60
local POW2 = {1, 2, 4, 8, 16, 32, 64, 128}   -- POW2[s + 1] is 2^s, for the shift at the end of a row

local escapes = {}
local seed = 7
for i = 1, SIZE * SIZE do
  seed = (seed * 1103 + 12345) % 65536
  escapes[i] = seed >= 32768 and 1 or 0
end

local total = 0
for _ = 1, tonumber(arg[1]) do
  local sum, byte_acc, bit_num = 0, 0, 0
  local k = 0
  for _ = 0, SIZE - 1 do
    for x = 0, SIZE - 1 do
      k = k + 1
      local escape = escapes[k]
      byte_acc = byte_acc * 2 + escape
      bit_num = bit_num + 1
      if bit_num == 8 then
        sum = sum + byte_acc
        byte_acc = 0
        bit_num = 0
      elseif x == SIZE - 1 then
        byte_acc = byte_acc * POW2[9 - bit_num]
        sum = sum + byte_acc
        byte_acc = 0
        bit_num = 0
      end
    end
  end
  total = total + sum
end
print(total)
