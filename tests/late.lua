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
