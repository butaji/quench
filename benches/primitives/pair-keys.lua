-- CD: a cell of the grid is looked for in a tree whose keys are points: x decides, then y. 256 cells, 8 levels.
local Point = {}
local function point(x, y) return setmetatable({x = x, y = y}, {__index = Point}) end
local function compare(a, b)
  if a == b then return 0 elseif a < b then return -1 elseif a > b then return 1 elseif a == a then return 1 else return -1 end
end
function Point:compare_to (other)
  local result = compare(self.x, other.x)
  if result ~= 0 then return result end
  return compare(self.y, other.y)
end
local function build(lo, hi)
  if lo > hi then return nil end
  local mid = (lo + hi - (lo + hi) % 2) / 2
  return {key = point((mid - mid % 16) / 16 * 2.0, mid % 16 * 2.0), value = mid, left = build(lo, mid - 1), right = build(mid + 1, hi)}
end
-- AT RUN TIME
local root = build(0, 255)
local function find(key)
  local node = root
  while node do
    local c = key:compare_to(node.key)
    if c == 0 then return node elseif c < 0 then node = node.left else node = node.right end
  end
  return nil
end
local sum = 0
for r = 1, tonumber(arg[1]) do
  for i = 0, 63 do
    local node = find(point((i * 7 % 17) * 2.0, (i * 5 % 16) * 2.0))
    if node then sum = sum + node.value end
  end
end
print(string.format("%d", sum))
