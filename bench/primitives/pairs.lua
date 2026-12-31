local rounds = tonumber(arg[1] or "0")
local checksum = 0
for round = 0, rounds - 1 do
  local points = {}
  local a, b, c = round % 97, round % 89, round % 101
  for i = 0, 15 do
    points[i] = {
      (i * 17 + a * 3) % 97 - 48,
      (i * i * 5 + b * 7) % 89 - 44,
      (i * 11 + c * c * 3) % 101 - 50
    }
  end
  for i = 0, 15 do
    local p = points[i]
    for j = i + 1, 15 do
      local q = points[j]
      local dx, dy, dz = p[1] - q[1], p[2] - q[2], p[3] - q[3]
      checksum = checksum + dx * dx + dy * dy + dz * dz
    end
  end
end
print(checksum)
