local function calc(a, b)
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
print("slot ops ok")
