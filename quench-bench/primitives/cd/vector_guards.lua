local Vector = {first_idx = 79}
function Vector.new()
    local size = 10
    local obj = {storage = {n = size}, first_idx = 1, last_idx = 1}
    return setmetatable(obj, {__index = Vector})
end
function Vector:push(x)
    if self.storage == nil then return end
    if self.last_idx > self.storage.n then return end
    self.storage[self.last_idx] = x
    self.last_idx = self.last_idx + 1
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local v = Vector.new()
    v:push(7)
    total = total + (v.last_idx + v.storage[1])
end
print(total)
