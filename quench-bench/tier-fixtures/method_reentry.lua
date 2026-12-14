local function method(n)
    return function(callback) callback(); return n end
end

local function install(target, n) target.read = method(n) end
local function skip() end

local a, b = {}, {}
install(a, 1)
install(b, 3)
local function both(callback) return 10 * a.read(callback) + b.read(skip) end

local sum = 0
for i = 1, 12000 do sum = sum + both(skip) end
local active = both(function() install(a, 2) end)
local next_read = both(skip)
for i = 1, 12000 do sum = sum + both(skip) end
local ok, thrown = pcall(both, function()
    install(a, 5)
    error("7", 0)
end)
assert(not ok)
print(sum, active, next_read, thrown, both(skip))
