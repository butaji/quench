local function probe() error('missing') end
local alloc_array
local ok, make = pcall(probe, 'optional')
if ok then
    alloc_array = function (n)
        local t = make(n, 1)
        t.n = n
        return t
    end
else
    alloc_array = function (n)
        local t = {}
        t.n = n
        return t
    end
end

local Vector = {first_idx = 79}
function Vector.new()
    local obj = {storage = nil, first_idx = 1, last_idx = 1}
    return setmetatable(obj, {__index = Vector})
end
function Vector:init()
    if self.storage == nil then self.storage = alloc_array(10) end
    self.storage[1] = 7
    self.last_idx = self.last_idx + 1
end
local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local v = Vector.new()
v:init()
print(v.first_idx + n)
