-- Havlak: a set over a list: a number goes in if it isn't there yet. 100 sets live, each gets four numbers, one of them twice.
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

local Set = {}
function Set.new () return setmetatable({items = Vector.new()}, {__index = Set}) end
function Set:contains (obj) return self.items:has_some(function (it) return it == obj end) end
function Set:add (obj) if not self:contains(obj) then self.items:append(obj) end end
function Set:size () return self.items.last_idx - self.items.first_idx end
-- AT RUN TIME
local sets, n = {}, 0
for r = 1, tonumber(arg[1]) do
  for i = 1, 100 do
    local s = Set.new()
    s:add(i) s:add(r) s:add(i) s:add(i + r)
    sets[i] = s
    n = n + s:size()
  end
end
print(n)
