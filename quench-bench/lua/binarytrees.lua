-- The Computer Language Benchmarks Game: binary-trees
local function BottomUpTree(depth)
  if depth > 0 then
    depth = depth - 1
    local left = BottomUpTree(depth)
    local right = BottomUpTree(depth)
    return { left, right }
  else
    return { false, false }
  end
end

local function ItemCheck(tree)
  if tree[1] then
    return 1 + ItemCheck(tree[1]) + ItemCheck(tree[2])
  else
    return 1
  end
end

local N = 13
local mindepth = 4
local maxdepth = mindepth + 2
if maxdepth < N then
  maxdepth = N
end

do
  local stretchdepth = maxdepth + 1
  local stretchtree = BottomUpTree(stretchdepth)
  print("stretch tree of depth " .. stretchdepth .. "\t check: " .. ItemCheck(stretchtree))
end

local longlivedtree = BottomUpTree(maxdepth)
for depth = mindepth, maxdepth, 2 do
  local iterations = math.floor(2 ^ (maxdepth - depth + mindepth))
  local check = 0
  for i = 1, iterations do
    check = check + ItemCheck(BottomUpTree(depth))
  end
  print(string.format("%d\t trees of depth %d\t check: %d", iterations, depth, check))
end
print("long lived tree of depth " .. maxdepth .. "\t check: " .. ItemCheck(longlivedtree))
