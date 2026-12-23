local n = 0
local t = setmetatable({}, {__index = function(_, key)
    n = n + 1
    return key .. "?"
end})
local function read(o) return o.x end
assert(read(t) == "x?" and read(t) == "x?" and n == 2)
t.x = false
assert(read(t) == false and n == 2)
t.x = 42
assert(read(t) == 42)
t.x = nil
assert(read(t) == "x?" and n == 3)
local a = {x = 3}
local b = setmetatable({y = 4}, {__index = {x = 9}})
for i = 1, 100 do
    assert(read(a) == 3 and read(b) == 9 and read({}) == nil)
end
setmetatable(b, {__index = {x = 11}})
assert(read(b) == 11)
print("field checks passed")
