local cache = {}
local function initialize(owner, child, value) child.x = value end
local function load(name, value)
    if cache[name] == nil then
        local owner = {exports = {}}
        cache[name] = owner.exports
        initialize(owner, owner.exports, value)
        cache[name] = owner.exports
    end
    return cache[name].x
end
print(load("cd", arg[1] and 26 or 24))
