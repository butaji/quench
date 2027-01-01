-- Havlak's eager Set.new(): publish all preallocated sets, then populate them.
local function alloc_array(n)
  local t = {}
  t.n = n
  return t
end
local Vector = {}
function Vector.new(size)
  local obj = {storage = size and size > 0 and alloc_array(size) or nil,
               first_idx = 1, last_idx = 1}
  return setmetatable(obj, {__index = Vector})
end
function Vector:append(elem)
  if self.storage == nil then
    self.storage = alloc_array(10)
  elseif self.last_idx > self.storage.n then
    local larger = alloc_array(2 * self.storage.n)
    for i = 1, self.storage.n do larger[i] = self.storage[i] end
    self.storage = larger
  end
  self.storage[self.last_idx] = elem
  self.last_idx = self.last_idx + 1
end
function Vector:has_some(fn)
  for i = self.first_idx, self.last_idx - 1 do
    if fn(self.storage[i]) then return true end
  end
  return false
end
local Set = {}
function Set.new(size)
  return setmetatable({items = Vector.new(size or 10)}, {__index = Set})
end
function Set:contains(obj)
  return self.items:has_some(function(it) return it == obj end)
end
function Set:add(obj)
  if not self:contains(obj) then self.items:append(obj) end
end
function Set:size()
  return self.items.last_idx - self.items.first_idx
end
local sets, total = {}, 0
for r = 1, tonumber(arg[1]) do
  for i = 1, 100 do sets[i] = Set.new() end
  for i = 1, 100 do
    local s = sets[i]
    s:add(i) s:add(r) s:add(i) s:add(i + r)
    total = total + s:size()
  end
end
print(total)
