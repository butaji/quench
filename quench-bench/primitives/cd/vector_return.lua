local Vector = {first_idx = 79}
function Vector.new()
    local sum = 0
    for i = 1, 3 do sum = sum + i end
    local obj = {first_idx = 1, last_idx = sum}
    return setmetatable(obj, {__index = Vector})
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local v = Vector.new()
print(v.first_idx + n)
