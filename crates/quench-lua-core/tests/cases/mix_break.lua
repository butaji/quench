local i = 0
while true do
  i = i + 1
  if i >= 4 then break end
end
print(i)
for k = 1, 100 do
  if k * k > 50 then print("first", k) break end
end
local r = 0
repeat r = r + 3 until r > 10
print(r)
