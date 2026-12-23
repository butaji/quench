-- Regression coverage for while loops whose body ends with a slot update.
local function expect(got, want, label)
    assert(got == want, label .. ": expected " .. tostring(want) .. ", got " .. tostring(got))
end

local function stepped(x, bound, step)
    local visits = 0
    while x <= bound do
        visits = visits + 1
        x = x + step
    end
    return visits, x
end
local visits, last = stepped(1, 6, 2)
expect(visits, 3, "step count")
expect(last, 7, "step result")

local function descending(x, bound, step)
    local visits = 0
    while x >= bound do
        visits = visits + 1
        x = x - step
    end
    return visits, x
end
visits, last = descending(10, 2, 3)
expect(visits, 3, "reverse count")
expect(last, 1, "reverse result")

-- Both operands can be mutable local slots, including aliased parameter slots.
local function local_slots(x, bound, step)
    local alias = x
    local n = 0
    while alias <= bound do
        n = n + 1
        alias = alias + step
        x = alias
    end
    return n, x
end
visits, last = local_slots(0, 5, 2)
expect(visits, 3, "local slot count")
expect(last, 6, "local slot result")
local function alias_slots(x, bound, step)
    local n = 0
    while x <= bound do
        n = n + 1
        bound = bound - step
        x = x + step
    end
    return n, x, bound
end
local n, x, bound = alias_slots(0, 8, 2)
expect(n, 3, "aliased bound count")
expect(x, 6, "aliased x")
expect(bound, 2, "aliased bound")

local function exits(kind)
    local x, n = 0, 0
    while x <= 10 do
        n = n + 1
        if kind == "break" and n == 2 then break end
        if kind == "return" and n == 2 then return n end
        if kind == "goto" and n == 2 then goto done end
        x = x + 1
    end
    ::done::
    return n
end
expect(exits("break"), 2, "break")
expect(exits("return"), 2, "early return")
expect(exits("goto"), 2, "goto")

-- The comparison may change its bound, and must be called again next round.
local calls = 0
local bound_proxy = {value = 2}
local mt
local function operand(value) return setmetatable({value = value}, mt) end
mt = {__le = function(left, right)
    assert(left == bound_proxy)
    calls = calls + 1
    bound_proxy.value = bound_proxy.value - 1
    return right.value <= bound_proxy.value
end}
mt.__add = function(left, right) return operand(left.value + right) end
setmetatable(bound_proxy, mt)
local function metamethod_bound()
    local x = operand(0)
    local n = 0
    local step = 1
    while bound_proxy <= x do
        n = n + 1
        x = x + step
    end
    return n
end
expect(metamethod_bound(), 1, "metamethod bound")
expect(calls, 2, "comparison calls")

-- Closures retain the updated local slot across loop iterations.
local function captured_slot()
    local x = 0
    local seen = {}
    while x <= 2 do
        seen[#seen + 1] = function() return x end
        x = x + 1
    end
    return seen
end
local seen = captured_slot()
expect(seen[1](), 3, "captured slot 1")
expect(seen[2](), 3, "captured slot 2")
expect(seen[3](), 3, "captured slot 3")

print("Lua loop updates ok")
