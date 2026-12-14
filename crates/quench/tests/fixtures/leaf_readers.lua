local parent = {}
parent.__index = parent
local obj = setmetatable({}, parent)
local function left(t) return t.left end
local function right(t) return t.right end
obj.left = 1
obj.right = 2
obj.left = nil
obj.right = nil
for i = 1, 40 do
    assert(left(obj) == nil and right(obj) == nil)
end
parent.left = 99
parent.right = 42
print(left(obj), right(obj))
