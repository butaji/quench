local proto = {bias = 2}

local function make(n)
    local key = {}
    key.x = n
    return setmetatable(key, {__index = proto})
end
local function run(present)
    local node = {key = make(present and 26 or 31)}
    local current = present and node or nil
    if current == node then return current.key.x end
    return 24
end
print(run(arg[1]))
