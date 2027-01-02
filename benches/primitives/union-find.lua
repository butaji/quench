local function find(node)
  local root = node
  while root.up ~= root do root = root.up end
  while node ~= root do
    local up = node.up
    node.up = root
    node = up
  end
  return root
end

-- AT RUN TIME
local nodes, sum = {}, 0
for i = 1, 1000 do nodes[i] = {id = i} end
for r = 1, tonumber(arg[1]) do
  for i = 1, 1000 do nodes[i].up = nodes[i] end
  for i = 2, 1000 do find(nodes[i]).up = find(nodes[(i - i % 2) / 2]) end
  for i = 1, 1000 do sum = sum + find(nodes[i]).id end
end
print(string.format("%d", sum))
