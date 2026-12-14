local function add(a, b)
    local result = a + b
    return result * 2
end
local sum = 0
for i = 0, 4999 do sum = sum + add(i, 1) end
print(sum, add(2147483647, 1), add(math.maxinteger, 1))
local calls = 0
local obj = setmetatable({}, {
    __add = function(_, b)
        calls = calls + 1
        if b == 0 then error("stop") end
        return b + 1
    end
})
local ok = pcall(add, obj, 0)
local recovered = add(obj, 3)
print(ok, recovered, calls, add(4, 5))
