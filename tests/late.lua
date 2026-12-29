-- What needs the command line stays for the run, but it must meet what stood there before the lines behind it changed it.
do
  local A, B = {x = 1}, {x = 2}
  local t = arg[1] and A or B
  local x, n, y = t.x, 0, 0
  A.x = 5 B.x = 6
  local C = setmetatable({}, {__len = function() n = n + 1 return n end})
  local u = arg[1] and 7 or C
  local len = #u
  n = 10
  FIELD = 1
  if not arg[1] then y = FIELD end
  FIELD = 5
  assert(x == 2 and len == 1 and n == 10 and y == 1)
  local function same(x, a) local b = x and a or a return b == 2 end
  assert(same(arg[2], #arg + 2) and not same(arg[2], #arg + 3))
end
-- A list that is the newest object grows in place, while the lines behind the loop count what each of them made.
do
  local T, s = {}, 0
  local function deep(n, a) if n < 0 then return a end T[#T + 1] = n local x = deep(n - 1, a) T[#T] = nil return x - deep(n - 1, a - n) end
  for i = 1, 200 do s = (s + deep(7, i % 6)) % 1000003 end
  assert(s == 0 and #T == 0 and deep(8, 3) == 0)
end
-- Near its end a function that calls itself has a version of its own, for all that any of its calls passes.
do
  local function both(n, a) if n > 4 then return a end local s = 0 for i = 1, 2 do s = s + both(n + 1, a) end return s end
  local s = 0 for i = 1, 3 do s = s + both(2 + #arg, i - 1) end
  assert(s == 24 and both(2.0, 2.5) == 20)
  local name = arg[1] or "" assert(name == "" and #(arg[2] or "ab") == 2)
end
-- The loop ends what is done ahead: these classes are made when the finished program runs.
for i = 1, #arg + 1 do end
-- Methods over one that all inherit: each gets only the objects that have it. And one that calls itself, from a call that a loop lays out.
do
  local Shape = {} Shape.__index = Shape
  function Shape:area() return 0 end
  function Shape:power(k) if k < 0 then return 2 end return 3 * self:power(k - 1) end
  local A, B = {}, {} A.__index = A B.__index = B
  setmetatable(A, Shape) setmetatable(B, Shape)
  function A:area() return self.r end
  function B:area() return self.q end
  local all = {setmetatable({r = 5}, A), setmetatable({q = 7}, B)}
  local sum = 0
  for i = 1, 2 do sum = sum * 10 + all[i]:area() end
  assert(sum == 57)
  sum = 0
  for i = 1, 5 do sum = sum + all[1]:power(i) end
  assert(sum == 2178)
end
