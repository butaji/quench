local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
print(fib(15))
local function fact(n) if n == 0 then return 1 end return n * fact(n - 1) end
print(fact(10))
local Point = {}
Point.__index = Point
function Point.new(x, y) return setmetatable({x = x, y = y}, Point) end
function Point:sum() return self.x + self.y end
function Point.add(a, b) return Point.new(a.x + b.x, a.y + b.y) end
local p = Point.new(1, 2):add(Point.new(10, 20))
print(p:sum(), p.x, p.y)
