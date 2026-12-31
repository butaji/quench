-- What single operations cost: nanoseconds for one, without the loop around them. Same file for quench, lua5.4 and luajit.
local clock, N = os.clock, tonumber(arg[1] or "2000000")
local sink
local tests = {}
local function test(name, times, run, expected) tests[#tests + 1] = {name = name, times = times, run = run, expected = expected} end

test("loop", 1, function(n) local x = 0 for i = 1, n do x = i end return x end, N)
test("while", 1, function(n) local i = 0 while i < n do i = i + 1 end return i end, N)
test("move", 4, function(n) local a, b, c, d = 1, 2, 3, 4 for i = 1, n do a = b c = d b = c d = a end return a end, N % 2 == 0 and 4 or 2)
test("int +", 4, function(n) local x, k = 0, 3 for i = 1, n do x = x + k x = x + i x = x + k x = x + i end return x end, N * (N + 7))
test("int + const", 4, function(n) local x = 0 for i = 1, n do x = x + 1 x = x + 2 x = x + 3 x = x - 4 end return x end, 2 * N)
test("int *", 4, function(n) local x, k = 1, 3 for i = 1, n do x = i * k x = i * k x = i * k x = i * k end return x end, 3 * N)
test("int %", 4, function(n) local x, k = 1, 7 for i = 1, n do x = i % k x = i % k x = i % k x = i % k end return x end, N % 7)
test("float +", 4, function(n) local x, k = 0.5, 1.25 for i = 1, n do x = x + k x = x + k x = x + k x = x + k end return x end, 0.5 + 5 * N)
test("float *", 4, function(n) local x, y, k = 0.5, 1.5, 1.25 for i = 1, n do x = y * k x = y * k x = y * k x = y * k end return x end, 1.875)
test("float /", 4, function(n) local x, y, k = 0.5, 1.5, 1.25 for i = 1, n do x = y / k x = y / k x = y / k x = y / k end return x end, 1.2)
test("if <", 4, function(n) local x, k = 0, 5 for i = 1, n do if i < k then x = 1 end if i < k then x = 1 end if i < k then x = 1 end if i < k then x = 1 end end return x end, 1)
test("if == const", 4, function(n) local x = 0 for i = 1, n do if i == 5 then x = 1 end if i == 6 then x = 1 end if i == 7 then x = 1 end if i == 8 then x = 1 end end return x end, N >= 5 and 1 or 0)
test("if truth", 4, function(n) local x, t = 0, true for i = 1, n do if t then x = 1 end if t then x = 2 end if t then x = 3 end if t then x = 4 end end return x end, 4)
test("if not", 4, function(n) local x, t = 0, true for i = 1, n do if not t then x = 1 end if not t then x = 2 end if not t then x = 3 end if not t then x = 4 end end return x end, 0)
test("field read", 4, function(n) local o, x = {a = 1, b = 2, c = 3, d = 4}, 0 for i = 1, n do x = o.a x = o.b x = o.c x = o.d end return x end, 4)
test("field write", 4, function(n) local o = {a = 1, b = 2, c = 3, d = 4} for i = 1, n do o.a = i o.b = i o.c = i o.d = i end return o.a end, N)
test("field update", 2, function(n) local o = {a = 1, b = 2} for i = 1, n do o.a = o.a + 1 o.b = o.b + 1 end return o.a end, N + 1)
test("array read", 4, function(n) local t, x, k = {1, 2, 3, 4}, 0, 2 for i = 1, n do x = t[k] x = t[k] x = t[k] x = t[k] end return x end, 2)
test("array read const", 4, function(n) local t, x = {1, 2, 3, 4}, 0 for i = 1, n do x = t[1] x = t[2] x = t[3] x = t[4] end return x end, 4)
test("array write", 4, function(n) local t, k = {1, 2, 3, 4}, 2 for i = 1, n do t[k] = i t[k] = i t[k] = i t[k] = i end return t[2] end, N)
test("length", 4, function(n) local t, x = {1, 2, 3, 4}, 0 for i = 1, n do x = #t x = #t x = #t x = #t end return x end, 4)
local up = 0
test("upvalue read", 4, function(n) local x = 0 for i = 1, n do x = up x = up x = up x = up end return x end, 0)
test("upvalue write", 4, function(n) for i = 1, n do up = i up = i up = i up = i end return up end, N)
local function none() end
local function same(a) return a end
local function sum3(a, b, c) return a + b + c end
test("call 0", 2, function(n) for i = 1, n do none() none() end return 0 end, 0)
test("call 1", 2, function(n) local x = 0 for i = 1, n do x = same(i) x = same(i) end return x end, N)
test("call 3", 2, function(n) local x = 0 for i = 1, n do x = sum3(i, 1, 2) x = sum3(i, 1, 2) end return x end, N + 3)
local Class = {} Class.__index = Class
function Class:get() return self.v end
function Class:set(v) self.v = v end
test("method get", 2, function(n) local o, x = setmetatable({v = 1}, Class), 0 for i = 1, n do x = o:get() x = o:get() end return x end, 1)
test("method set", 2, function(n) local o = setmetatable({v = 1}, Class) for i = 1, n do o:set(i) o:set(i) end return o.v end, N)
test("library call", 2, function(n) local abs, x = math.abs, 0 for i = 1, n do x = abs(i) x = abs(i) end return x end, N)
test("closure", 1, function(n) local f for i = 1, n do f = function() return i end end return f() end, N)
test("empty table", 1, function(n) local t for i = 1, n do t = {} end return t and 1 end, 1)
test("table 2 fields", 1, function(n) local t for i = 1, n do t = {x = i, y = i} end return t.x end, N)
test("list of 3", 1, function(n) local t for i = 1, n do t = {i, i, i} end return t[1] end, N)
test("text ..", 1, function(n) local s, a = "", "ab" for i = 1, n do s = a .. "cd" end return s end, "abcd")
test("text ==", 4, function(n) local x, a, b = 0, "ab", "cd" for i = 1, n do if a == b then x = 1 end if a == b then x = 1 end if a == b then x = 1 end if a == b then x = 1 end end return x end, 0)

-- ops.lua N NAME does N rounds of one of them, for who counts instructions
if arg[2] then
  assert(N > 0 and N % 1 == 0)
  for i = 1, #tests do
    local t = tests[i]
    if t.name == arg[2] then
      tests = nil   -- what the collector finds alive is this operation's, not the suite's
      assert(t.run(N) == t.expected, t.name)
      return
    end
  end
  error("unknown operation")
end

local function best(t) local m = 1e9 for i = 1, 5 do local s = clock() sink = t.run(N) local e = clock() - s if e < m then m = e end end return m * 1e9 / N end
local loop = 0
for i = 1, #tests do
  local t = tests[i]
  local ns = best(t)
  if i == 1 then loop = ns elseif t.name ~= "while" then ns = (ns - loop) / t.times end
  print(string.format("%s\t%.2f", t.name, ns))
end
