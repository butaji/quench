local function accumulate(value, first, last, stride)
    for i = first, last, stride do value = value + 3 end
    return value
end

local function decrease(value, n)
    for i = 1, n do value = value + -5 end
    return value
end

for _, n in ipairs({0, 1, 2, 3, 1024, 32769, 100003}) do
    print(accumulate(-7, 1, n, 1), decrease(11, n))
end
print(accumulate(2147483640, 1, 7, 1), decrease(-2147483640, 9))
print(accumulate(0, 2147483640, 2147483647, 1))
print(accumulate(1, 11, -10, -3), accumulate(1, -6, 12, 2))
print(accumulate(0.5, 1, 20, 1), accumulate(5, 1.5, 8.5, 0.5))

local calls = 0
local mt = {__add = function(value, delta)
    calls = calls + 1
    if calls == 4 then return delta end
    return value
end}
print(accumulate(setmetatable({}, mt), 1, 14, 1), calls)
