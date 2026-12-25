local Point = {}
Point.__index = Point
function Point.new(x, y) return setmetatable({x = x, y = y}, Point) end
function Point:add(n) self.x = self.x + n; self.y = self.y + self.x % 7; return self.y end
local function count(n) local s = 0 for i = 1, n do s = s + i % 3 end return s end
local function fields(p, n) for i = 1, n do p.x = p.x + i; p.y = p.y + p.x % 7 end return p.y end
local function methods(p, n) local s = 0 for i = 1, n do s = s + p:add(i) end return s end
local function floats(n) local s = 0.5 for i = 1, n do s = s * 0.5 + i end return s end
local function array(a, n) local s = 0 for i = 1, n do a[i] = i * 2 end for i = 1, n do s = s + a[i] end return s end
local function joined(n) local s, k = 0, 0 for i = 1, n do if i % 2 == 0 then k = i else k = k + 1 end s = s + k end return s end
local function closures(n) local s = 0 local function up(k) s = s + k end for i = 1, n do up(i) end return s end
local function sieve(n)
  local f, c = {}, 0
  for i = 1, n do f[i] = true end
  for i = 2, n do if f[i] then c = c + 1 for j = i + i, n, i do f[j] = false end end end
  return c
end
local function index(a, b, n) for i = 1, n do local k = (i - 0.3 * a[i]) // 1 | 0 b[i] = a[k + 5] end return b[n] end
local function run(n)
  local p = Point.new(1, 2)
  return {count(n), fields(p, n), methods(p, n), floats(n), array({}, n), joined(n), closures(n)}
end
local kept, from, to = {}, {}, {}
for i = 1, 520 do from[i] = i % 17 / 30 end
local steps = {count = count, floats = floats, array = function(n) return array(kept, n) end, joined = joined, closures = closures, sieve = sieve, index = function(n) return index(from, to, n) end,
  fields = function(n) return fields(Point.new(1, 2), n) end, methods = function(n) return methods(Point.new(1, 2), n) end}
local function go(step, calls) local r for k = 1, calls do r = step(500) end print(r) end
if arg[1] then
  for r = 1, 100 do if r == 100 then collectgarbage() io.open(arg[2]):read("a") end go(steps[arg[1]], 200) end
else
  local out
  for r = 1, 40 do out = run(500) end
  print(table.concat(out, " "))
end
