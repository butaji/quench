local function read(node, n)
    if n == 0 then return 0 end
    return node.child.value + read(node, n - 1)
end

local function sample(node)
    local total, rounds = 0, 500
    while rounds > 0 do
        total = total + read(node, 40)
        rounds = rounds - 1
    end
    print(total)
end

local child = {99, 98}
local node = {97}
node.child = child
child.value = 3
sample(node)
child.value = 5
sample(node)
local misses = 0
setmetatable(child, {__index = function(_, name)
    if name == 'value' then
        misses = misses + 1
        return 7
    end
end})
child.value = nil
sample(node)
print(misses)
node.child = {96, other = 9, value = 11}
sample(node)
