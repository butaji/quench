local Vector = {first_idx = 79}
function Vector.new()
    local obj = {storage = nil, first_idx = 1, last_idx = 1}
    return setmetatable(obj, {__index = Vector})
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local v = Vector.new()
    if v.storage == nil then total = total + 1 end
end
print(total)
