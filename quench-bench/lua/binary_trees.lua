-- Binary trees: build, check and discard many small trees of {left, right} tables.
local function make(depth)
  local node = {}
  if depth > 0 then
    node.left = make(depth - 1)
    node.right = make(depth - 1)
  end
  return node
end

local function check(node)
  if node.left then
    return 1 + check(node.left) + check(node.right)
  end
  return 1
end

local MAX_DEPTH = 14
local long_lived = make(MAX_DEPTH)

for depth = 4, MAX_DEPTH, 2 do
  local iterations = 1
  for _ = 1, MAX_DEPTH - depth + 4 do
    iterations = iterations * 2
  end
  local total = 0
  for _ = 1, iterations do
    total = total + check(make(depth))
  end
  print(string.format("%d trees of depth %d check: %d", iterations, depth, total))
end

print("long lived tree check: " .. check(long_lived))
