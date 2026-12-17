local proto = {bias = 2}

local function make(n)
    local key = {}
    key.x = n
    return setmetatable(key, {__index = proto})
end
local function run(n)
    local node = {key = make(n)}
    return node.key.x
end
print(run(arg[1] and 26 or 24))
