local Vector = {first_idx = 79}
function Vector:advance(elem)
    if self.storage == nil then self.storage = {n = 7} end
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
for i = 1, n do
    v:advance(i)
end
if n > 0 then print(v.storage.n) else print(0) end
