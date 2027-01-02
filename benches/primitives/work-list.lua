-- DeltaBlue, Havlak: a new list takes what there is to do; the first is taken off and may bring others, until it is empty.
local Vector = {}
function Vector.new ()
  return setmetatable({storage = nil, first_idx = 1, last_idx = 1}, {__index = Vector})
end
function Vector:append (elem)
  if self.storage == nil then
    self.storage = {n = 10}
  elseif self.last_idx > self.storage.n then
    local larger = {n = 2 * self.storage.n}
    for i = 1, self.storage.n do larger[i] = self.storage[i] end
    self.storage = larger
  end
  self.storage[self.last_idx] = elem
  self.last_idx = self.last_idx + 1
end
function Vector:is_empty () return self.last_idx == self.first_idx end
function Vector:each (fn) for i = self.first_idx, self.last_idx - 1 do fn(self.storage[i]) end end
function Vector:has_some (fn)
  for i = self.first_idx, self.last_idx - 1 do if fn(self.storage[i]) then return true end end
  return false
end
function Vector:remove_first ()
  if self:is_empty() then return nil end
  self.first_idx = self.first_idx + 1
  return self.storage[self.first_idx - 1]
end

-- AT RUN TIME
local nodes = {}
for i = 1, 64 do nodes[i] = {number = i, next = nil, other = nil} end
for i = 1, 31 do nodes[i].next = nodes[2 * i] nodes[i].other = nodes[2 * i + 1] end
local sum = 0
for r = 1, tonumber(arg[1]) do
  local todo = Vector.new()
  todo:append(nodes[1])
  while not todo:is_empty() do
    local node = todo:remove_first()
    sum = sum + node.number
    if node.next then todo:append(node.next) todo:append(node.other) end
  end
end
print(sum)
