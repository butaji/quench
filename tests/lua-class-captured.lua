local Point = {}
Point.__index = Point
local made = 0
local function fill(x, y) return setmetatable({x = x, y = y}, Point) end
function Point.new(x, y) made = made + 1; return fill(x, y) end
function Point:sum() return self.x + self.y end
local Other = {}
Other.__index = Other
function Other:sum() return self.x - self.y end
local function run(n)
  local s = 0
  for i = 1, n do
    local p = Point.new(i, s % 7)
    s = (s + p:sum() + p.x) % 1000003
  end
  return s
end
print(run(300000), made)
local first = Point
Point = Other
print(run == run, getmetatable(fill(1, 2)) == Other, getmetatable(fill(1, 2)) == first)
Point = {new = first.new, __index = Other}
print(run(300000), made)
local real = setmetatable
local calls = 0
setmetatable = function(t, m) calls = calls + 1; return real(t, m) end
print(run(300000), made, calls)
setmetatable = real
print(run(300000), made, calls)
print(pcall(function() for i = 1, 100000 do local t = setmetatable({x = i, y = 1}, i < 99999 and first or 5) end end))
