local Tree = {}
local function make()
    local tree = {root = nil}
    return setmetatable(tree, {__index = Tree})
end
local function run(n)
    local detector = {state = make()}
    detector.state.value = n
    return detector.state.value
end
print(run(arg[1] and 26 or 24))
