local Vector = {first_idx = 79}
function Vector:advance(elem)
    if self.storage == nil then self.storage = {n = 10} end
end
function Vector:size()
    return self.last_idx - self.first_idx
end
function Vector.new()
    local obj = {
        storage = nil,
        first_idx = 1,
        last_idx = 1
    }
    return setmetatable(obj, {__index = Vector})
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local v = Vector.new()
v:advance(1)
v:advance(1)
print(v.storage.n + n)
