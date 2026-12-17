-- Calls with positional arguments: fixed and variadic callees, missing and extra arguments,
-- methods with 0 to 4 arguments, multi-value tails, __call and pcall.
local function two(a, b) return a, b end
local function three(a, b, c) return c, b, a end
local function any(...) return select('#', ...), ... end
print(two(1), two(1, 2, 3))
print(three(1, 2))
print(any(), any(nil), any(1, nil, 3))
print(two(any(7, 8)))
print(any(two(4, 5)))
local function tail(...) return ... end
print(tail(two(1, 2)), tail(two(3, 4)))
print(select('#', tail()), select('#', tail(nil, nil)))

local obj = {n = 10}
function obj:m0() return self.n end
function obj:m1(a) return self.n + a end
function obj:m2(a, b) return self.n + a + b end
function obj:m3(a, b, c) return self.n + a + b + c end
function obj:m4(a, b, c, d) return self.n + a + b + c + d end
function obj:many(...) return self.n + select('#', ...) end
print(obj:m0(), obj:m1(1), obj:m2(1, 2), obj:m3(1, 2, 3), obj:m4(1, 2, 3, 4))
print(obj:m1(two(6, 7)), obj:many(two(6, 7)), obj:many(obj:m0()))
print(obj:m4(1, 2, 3, 4, 5), obj:many(1, 2, 3, 4, 5, 6))
print(obj:many(tail(1, 2, 3)), obj:m3(tail(1, 2, 3)))

local callable = setmetatable({}, {__call = function(self, a, b) return a, b, self ~= nil end})
print(callable(1, 2))
print(callable(two(9, 8)))
print(pcall(two, 1, 2))
print(pcall(function(a) return a end))
print(pcall(function(...) return select('#', ...) end, 1, nil, 3))
print(xpcall(function(a, b) return a + b end, print, 2, 3))

local t = {10, 20, 30, 40, 50}
print(table.unpack(t, 2, 4))
print(two(table.unpack(t)))
print(select(2, table.unpack(t)))
local function sum(...)
  local s = 0
  for i = 1, select('#', ...) do s = s + (select(i, ...)) end
  return s
end
print(sum(table.unpack(t)), sum(), sum(1, two(2, 3)))
local function pick(a, b, c, d, e, f) return f, e, d, c, b, a end
print(pick(1, 2, 3, 4, 5, 6, 7))
print(pick(table.unpack({1, 2, 3, 4, 5, 6})))
for i, v in ipairs({"x", "y"}) do print(i, v) end
for k, v in pairs({only = 1}) do print(k, v) end

-- more values than the spread arms reach a variadic function whole
local wide = {}
for i = 1, 20 do wide[i] = i end
print(select('#', table.unpack(wide)))
print(table.unpack(wide))
print(select(-1, table.unpack(wide)))
print(pick(table.unpack(wide)))
