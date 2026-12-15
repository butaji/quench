-- Exercise the same call sites with zero, one and multiple trailing values.
local token = {}
local calls = 0
local function produce(n)
    calls = calls + 1
    if n == 0 then return end
    if n == 1 then return token end
    if n == 2 then return nil end
    return token, 7
end

local function fixed(first, second, third)
    if first ~= token then error("prefix") end
    if second == nil then return 2 end
    if second ~= token then error("identity") end
    return third or 1
end

local function count(first, ...)
    return select("#", ...)
end

local function relay(f, n)
    return f(token, produce(n))
end

local sum = 0
for i = 1, 1000 do
    sum = sum + relay(fixed, 1) + relay(fixed, 0) + relay(fixed, 2) + relay(fixed, 3)
    sum = sum + relay(count, 1) + relay(count, 0) + relay(count, 2) + relay(count, 3)
end
local ok = pcall(relay, false, 1)
print(sum, calls, ok, relay(fixed, 1))
