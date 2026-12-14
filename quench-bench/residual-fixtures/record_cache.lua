local cache = {}
local function read(key)
    local value = cache[key]
    if value == nil then
        print("new")
        value = {}
        value.name = key
        cache[key] = value
    end
    return value
end

local a = read("first")
local b = read("second")
local c = read("first")
print(a.name)
print(b.name)
print(c.name)
