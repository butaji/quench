-- DeltaBlue, Havlak: objects that own a list with one or two elements: made, filled, read once, and let go. 200 stay alive.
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
local kept, sum = {}, 0
for r = 1, tonumber(arg[1]) do
  for i = 1, 200 do
    local variable = {value = i, constraints = Vector.new(), mark = 0}
    variable.constraints:append(i)
    if i % 2 == 0 then variable.constraints:append(r) end
    local before = kept[i]
    if before then before.constraints:each(function (c) sum = sum + c end) end
    kept[i] = variable
  end
end
print(sum)
