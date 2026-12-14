local function first(x) return x + 1 end
local function second(x) return x + 10 end
current = first
local function keep() end
local function replace() current = second end
local function restore() current = first; error(3, 0) end

local function invoke(callback, x)
    local saved = current
    local copy = saved
    local ok, delta = pcall(callback)
    if not ok then x = x + delta end
    return copy(x)
end

local sum = 0
for i = 0, 11999 do sum = sum + invoke(keep, i) end
local before = invoke(replace, 1)
for i = 0, 11999 do sum = sum + invoke(keep, i) end
print(sum, before, invoke(restore, 1), invoke(keep, 1))
