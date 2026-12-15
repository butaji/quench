-- Layout corpus: the run-time code of a Lua program under --no-jit (no scored suite code):
-- classes on metatables, closures, multiple returns and varargs, strings, table growth and
-- removal, integer and float arithmetic, iteration, protected calls, and enough allocation
-- churn to run collections. Prints one checksum.

local Point = {}
Point.__index = Point
function Point.new(x, y) return setmetatable({ x = x, y = y }, Point) end
function Point:add(other) return Point.new(self.x + other.x, self.y + other.y) end
function Point:len2() return self.x * self.x + self.y * self.y end
Point.__add = Point.add
Point.__eq = function(a, b) return a.x == b.x and a.y == b.y end
Point.__tostring = function(p) return "(" .. p.x .. "," .. p.y .. ")" end

local Shape = setmetatable({}, { __index = Point })
Shape.__index = Shape
function Shape.new(x, y, r)
  local s = Point.new(x, y)
  s.r = r
  return setmetatable(s, Shape)
end
function Shape:area() return 3.14159 * self.r * self.r end

local function counter()
  local n = 0
  return function(step) n = n + (step or 1); return n end
end

local function minmax(...)
  local lo, hi = math.huge, -math.huge
  for i = 1, select("#", ...) do
    local v = select(i, ...)
    if v < lo then lo = v end
    if v > hi then hi = v end
  end
  return lo, hi
end

local function nothing() end

local function queue_work(n)
  local q, sum = {}, 0
  for i = 1, n do q[#q + 1] = i * 3 % 7 end
  table.insert(q, 1, 42)
  while #q > 0 do sum = sum + table.remove(q) end
  return sum
end

local function words(text)
  local list = {}
  for w in string.gmatch(text, "%a+") do list[#list + 1] = string.lower(w) end
  table.sort(list)
  return table.concat(list, ",")
end

local function churn(rounds)
  local keep = {}
  for i = 1, rounds do
    local t = { i, tostring(i), { i * 0.5 } }
    if i % 97 == 0 then keep[#keep + 1] = t end
  end
  return #keep
end

local function fails(x)
  if x % 5 == 0 then error("bad " .. x) end
  return x
end

local check = 0
local tick = counter()
local rounds = tonumber(arg[1]) or 200
for round = 1, rounds do
  local p = Point.new(round, round + 1) + Point.new(1, 2)
  local s = Shape.new(round, 2, round % 4 + 1)
  check = check + p:len2() % 1000 + math.floor(s:area()) + s:len2() % 7
  if p == Point.new(round + 1, round + 3) then check = check + 1 end
  check = check + #tostring(p)
  local lo, hi = minmax(round, 3, round * 2, -round)
  check = check + hi - lo + tick(2)
  nothing()
  check = check + queue_work(round % 50 + 10)
  local ok, err = pcall(fails, round)
  if not ok then check = check + #err end
  local acc = 0.0
  for i = 1, 100 do acc = acc + math.sqrt(i) * 0.5 end
  check = check + math.floor(acc) + (round // 3) + (round % 7)
  local map = {}
  for i = 1, 20 do map["k" .. i] = i end
  for _, v in pairs(map) do check = check + v end
  for i, v in ipairs({ 5, 6, 7 }) do check = check + i * v end
  check = check + #string.format("%d:%s:%.2f", round, "x", round / 3)
  check = check + #string.rep("ab", round % 10) + (string.find("hello world", "wor") or 0)
  check = check + #string.sub("abcdefgh", 2, round % 6 + 2) + string.byte("A")
end
check = check + #words("The quick brown Fox jumps over the lazy dog") + churn(rounds * 100)
print(check)
