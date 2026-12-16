local function alloc_array(n)
    local t = {}
    t.n = n
    return t
end
local Vector = {_CLASS = 'Vector'}
function Vector.new(size)
    local obj = {
        storage = (size and size > 0) and alloc_array(size) or nil,
        first_idx = 1,
        last_idx = 1,
    }
    return setmetatable(obj, {__index = Vector})
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local a = Vector.new(1)
    total = total + a.storage.n
end
print(total)
