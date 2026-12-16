for i = 10, 1, -3 do io.write(i, " ") end
print()
for i = 1, 2, 0.5 do io.write(tostring(i), " ") end
print()
for i = 3, 1 do print("never") end
local n = 0
for i = 1, 20000 do n = n + i end
print(n)
local k = 0
while true do
  k = k + 1
  if k >= 5 then break end
end
print(k)
local r = 0
repeat
  local step = r + 2
  r = step
until step >= 7
print(r)
for _, v in ipairs({"a", "b", "c"}) do io.write(v) end
print()
local keys = {}
for key, value in pairs({x = 1}) do keys[#keys + 1] = key .. "=" .. value end
print(keys[1])
for i = 1, 3 do
  for j = 1, 3 do
    if j == 2 then break end
    io.write(i, j, " ")
  end
end
print()
