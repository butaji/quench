local function find(t, x)
  for i, v in ipairs(t) do
    if v == x then return i end
  end
  return nil
end
print(find({5, 6, 7}, 6), find({5}, 9))
local function deep(n)
  local i = 0
  while true do
    i = i + 1
    if i > n then
      do return i * 100 end
    end
  end
end
print(deep(3))
local count = 0
for i = 1, 10 do
  for j = 1, 10 do
    if j > i then break end
    count = count + 1
  end
  if i == 4 then break end
end
print(count)
local function early(x)
  if x then return "yes", 1 end
  return "no", 2
end
print(early(true))
print(early(false))
