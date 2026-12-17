local cache = {}
local function load(name, value)
    if cache[name] == nil then cache[name] = value end
    return cache[name]
end
print(load("cd", arg[1] and 26 or 24))
