local Vector = {first_idx = 79}
function Vector.new()
    local obj = {storage = nil, first_idx = 1, last_idx = 1}
    return setmetatable(obj, {__index = Vector})
end
function Vector:step()
    self.last_idx = self.last_idx + 1
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local v = Vector.new()
    v:step()
    total = total + v.last_idx
end
print(total)
