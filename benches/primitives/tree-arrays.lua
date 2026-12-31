local count

local function build(depth)
  count = count + 1
  if depth == 1 then return {0, 0, 0} end
  local children = {}
  for i = 1, 4 do children[i] = build(depth - 1) end
  return children
end

local sum = 0
for r = 1, tonumber(arg[1]) do
  count = 0
  build(7)
  sum = sum + count
end
print(sum)
