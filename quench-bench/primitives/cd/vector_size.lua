local Vector = {first_idx = 79}
function Vector.new(size)
    local obj = {
        storage = (size and size > 0) and {n=size} or nil,
        first_idx = 1,
        last_idx = 1
    }
    return setmetatable(obj, {__index = Vector})
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local v = Vector.new()
v.last_idx = n + 1
print(v.last_idx - v.first_idx)
