local actions = {}
actions.a = function() return "first" end
actions.b = function() return "second" end

local function run(key)
    local action = actions[key]
    local result = action()
    return result
end

local first = run("a")
local second = run("b")
if arg[1] then print(first) else print(second) end
