local function first_big(limit)
  for i = 1, 100 do
    if i * i > limit then return i end
  end
  return -1
end
print(first_big(50), first_big(1e9))
local r = 0
repeat
  r = r + 1
  if r == 4 then break end
until false
print(r)
local function scan(xs)
  local hits = 0
  for _, x in ipairs(xs) do
    repeat
      if x < 0 then break end
      hits = hits + x
    until true
  end
  return hits
end
print(scan({1, -1, 2, -3, 4}))
local function nested_return()
  for i = 1, 3 do
    for j = 1, 3 do
      if i * j == 4 then return i, j end
    end
  end
end
print(nested_return())
print(pcall(function()
  for i = 1, 3 do
    if i == 2 then error({tag = "stop"}) end
  end
end) == false)
local t = {n = 0}
for i = 1, 3 do t.n = t.n + i end
print(t.n)
