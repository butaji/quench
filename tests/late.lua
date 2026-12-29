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
