local function initialize(owner, child, n)
    child.x = n
end
local function run(n)
    local owner = {exports = {}}
    initialize(owner, owner.exports, n)
    return owner.exports.x
end
print(run(arg[1] and 26 or 24))
