require "tests.lib.rest" local function calc(a, b)
    return a + b, a - b, a <= b
end
local sum, diff, le = calc(12, 3)
assert(sum == 15 and diff == 9 and not le)
sum, diff, le = calc(1.5, 2)
assert(sum == 3.5 and diff == -0.5 and le)
local calls = {}
local a = setmetatable({}, {
    __add = function(x, y) calls[#calls + 1] = "add"; return y end,
    __sub = function(x, y) calls[#calls + 1] = "sub"; return x end,
    __le = function(x, y) calls[#calls + 1] = "le"; return true end
})
local b = {}
sum, diff, le = calc(a, b)
assert(sum == b and diff == a and le and table.concat(calls) == "addsuble")
local function outer(x)
    local function inner(y) return x + y end
    x = x + 1
    return inner
end
assert(outer(8)(4) == 13)

local t, k = {10, 20}, 1
t[k] = t[k] + t[2]
assert(t[1] == 30)
local original = t
local function key()
    t = {99}
    return k
end
local function value()
    k = 2
    return 41
end
original[key()] = value()
assert(original[1] == 41 and original[2] == 20)
k, t = 1, original
local function table_value() return t end
assert(table_value()[key()] == 41 and t[1] == 99)
local hits = 0
slot_lookup = setmetatable({}, {
    __index = function(_, name) return #name end,
    __newindex = function(_, name, v) hits = hits + v + #name end
})
local name = "abc"
slot_lookup[name] = slot_lookup[name] + 1
assert(hits == 7)

local function assign_then_return(x, y)
    x, y = y, x
    x = x + 1
    return x, y
end
local first, second = assign_then_return(2, 5)
assert(first == 6 and second == 2)
local continued = false
local fail = setmetatable({}, {__newindex = function() error("stop") end})
local ok = pcall(function()
    fail[name] = 42
    continued = true
end)
assert(not ok and not continued)
print("slot ops ok")
