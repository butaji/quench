local initial_size = 10
local function alloc(n)
    local t = {}
    t.n = n
    return t
end

local Vector = {}
function Vector.new()
    local obj = {storage = nil, first_idx = 1, last_idx = 1}
    return setmetatable(obj, {__index = Vector})
end
function Vector:advance(elem)
    if self.storage == nil then self.storage = alloc(initial_size) end
    self.last_idx = self.last_idx + 1
end
function Vector:size()
    return self.last_idx - self.first_idx
end

local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local v = Vector.new()
for i = 1, n do v:advance(i) end
print(v:size())
