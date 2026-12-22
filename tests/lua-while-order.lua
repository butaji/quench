local function count(x, y)
    local n = 0
    while x <= y do
        n = n + 1
        x = x + 1
        if n > 10 then error("stale comparison") end
    end
    return n
end
assert(count(2, 4) == 3 and count(2.5, 4) == 2 and count(0/0, 1) == 0)
local function down(x, y)
    local n = 0
    while x >= y do
        n = n + 1
        if n == 2 then return n end
        x = x - 1
    end
    return n
end
assert(down(4, 3) == 2 and down(1, 3) == 0)
local function reversed(x, y)
    while x >= y do break end
end
local hits = 0
local a, b = {}, {}
setmetatable(b, {__le = function(left, right)
    assert(left == b and right == a)
    hits = hits + 1
    return "truthy"
end})
setmetatable(a, getmetatable(b))
reversed(a, b)
assert(hits == 1)
local function change(x, y)
    while x <= y do
        x = "done"
    end
end
assert(not pcall(change, 0, 1))
local i = 0
local function next_value()
    i = i + 1
    return i
end
while next_value() <= 2 do end
assert(i == 3)
local function literal(x) return x + 2, x - 2, x * 2 end
local value = setmetatable({}, {
    __add = function(_, y) return y + 1 end,
    __sub = function(_, y) return y - 1 end,
    __mul = function(_, y) return y * 2 end
})
local sum, diff, product = literal(value)
assert(sum == 3 and diff == 1 and product == 4)
print("Lua ordered loops ok")
