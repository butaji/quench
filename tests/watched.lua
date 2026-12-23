local Point = {}
Point.__index = Point
function Point.new(x, y) return setmetatable({x = x, y = y}, Point) end
function Point:add(p) return Point.new(self.x + p.x, self.y + p.y) end
local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
local at, sum = Point.new(0, 0), 0
for i = 1, 4000 do
  at = at:add(Point.new(i, 1))
  for j = 1, 3 do sum = sum + j end
  local k = 0
  while k < 4 do k = k + 1; if k == 3 then sum = sum + k end end
  repeat k = k - 1 until k == 0
end
for _, v in ipairs({1, 2, 3}) do sum = sum + v end
print(fib(18), at.x, at.y, sum)
