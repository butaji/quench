local modules = {}
local function load(name, n)
    local owner = {exports = {}}
    modules[name](owner, owner.exports, n)
    return owner.exports.x
end
modules.cd = function(owner, child, n) child.x = n end
print(load("cd", arg[1] and 26 or 24))
