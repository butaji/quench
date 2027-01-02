-- DeltaBlue: a plan is a list of constraints of two classes; each writes one variable from another.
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

local Equality, Scale = {}, {}
function Equality:execute ()
  if self.direction == 'forward' then self.v2.value = self.v1.value else self.v1.value = self.v2.value end
end
function Scale:execute ()
  if self.direction == 'forward' then
    self.v2.value = self.v1.value * self.scale.value + self.offset.value
  else
    self.v1.value = (self.v2.value - self.offset.value) / self.scale.value
  end
end
-- AT RUN TIME
local plan, first = Vector.new(), {value = 3}
local last, scale, offset = first, {value = 3}, {value = 1}
for i = 1, 100 do
  local next = {value = i}
  if i % 6 == 0 then
    plan:append(setmetatable({v1 = next, v2 = last, scale = {value = 1}, offset = offset, direction = 'backward'}, {__index = Scale}))
    plan:append(setmetatable({v1 = last, v2 = next, scale = scale, offset = offset, direction = 'forward'}, {__index = Scale}))
  else
    plan:append(setmetatable({v1 = last, v2 = next, direction = 'forward'}, {__index = Equality}))
  end
  last = i % 20 == 0 and first or next
end
local sum = 0
for r = 1, tonumber(arg[1]) do
  first.value = r % 7
  plan:each(function (c) c:execute() end)
  sum = sum + last.value % 1000
end
print(string.format("%d", sum))
