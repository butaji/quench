-- Stock Vector:append with its alloc_array helper and method-call boundary.
local function alloc_array(n)
  local array = {}
  array.n = n
  return array
end

local Vector = {}
function Vector.new()
  return setmetatable({storage = nil, first_idx = 1, last_idx = 1}, {__index = Vector})
end
function Vector:append(value)
  if self.storage == nil then
    self.storage = alloc_array(10)
  elseif self.last_idx > self.storage.n then
    local new_storage = alloc_array(2 * self.storage.n)
    for i = 1, self.storage.n do new_storage[i] = self.storage[i] end
    self.storage = new_storage
  end
  self.storage[self.last_idx] = value
  self.last_idx = self.last_idx + 1
end

local sum = 0
for round = 1, tonumber(arg[1]) do
  local vector = Vector.new()
  for i = 1, 1000 do vector:append(i) end
  for i = vector.first_idx, vector.last_idx - 1 do sum = sum + vector.storage[i] end
end
print(sum)
