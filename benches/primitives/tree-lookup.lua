local function insert(tree, key)
  if not tree then return {key = key} end
  if key < tree.key then tree.left = insert(tree.left, key) else tree.right = insert(tree.right, key) end
  return tree
end

local tree
local x, sum = 7, 0
for i = 1, 1000 do
  x = (x * 1103 + 12345) % 65536
  tree = insert(tree, x)
end

local function find(key)
  local node = tree
  while node do
    if key == node.key then return true end
    if key < node.key then node = node.left else node = node.right end
  end
  return false
end

for r = 1, tonumber(arg[1]) do
  x = (x * 1103 + 12345) % 65536
  if find(x) then sum = sum + 1 end
end
print(sum)
