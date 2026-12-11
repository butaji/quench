-- String building with concatenation, table.concat, string.format, sub, byte and char.
local ROUNDS = 90
local N = 20000

local joined = ""
for round = 1, ROUNDS do
  local parts = {}
  for i = 1, N do
    parts[#parts + 1] = string.format("%05d:%s", i + round, string.rep("x", i % 7))
  end
  joined = table.concat(parts, ",")
end

print("joined length: " .. #joined)
print("first: " .. string.sub(joined, 1, 20))

local acc = ""
for i = 1, 3000 do
  acc = acc .. string.char(97 + i % 26)
end
print("acc length: " .. #acc)
print("acc head upper: " .. string.upper(string.sub(acc, 1, 10)))

local checksum = 0
for i = 1, #joined do
  checksum = (checksum * 31 + string.byte(joined, i)) % 1000000007
end
print("checksum: " .. checksum)

local separators = 0
for i = 1, #joined do
  if string.byte(joined, i) == 44 then
    separators = separators + 1
  end
end
print("separators: " .. separators)
