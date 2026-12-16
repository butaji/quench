local function base() return 5 end
local function create() return base() + 2 end
local Vector = {first_idx = 79}
function Vector.new()
    local obj = {storage = nil, first_idx = 1, last_idx = 1}
    return setmetatable(obj, {__index = Vector})
end
function Vector:init()
    if self.storage == nil then self.storage = {n = 10} else
        local j = 0
        while j < 1 do j = j + 1 end
        return
    end
    self.storage[self.last_idx] = create()
    self.last_idx = self.last_idx + 1
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local v = Vector.new()
    v:init()
    total = total + (v.last_idx + v.storage[1])
end
print(total)
