local function make(key) return {key = key} end

local function run(present)
    local child = {value = present and 26 or 33}
    local key = present and child or nil
    local entry = make(key)
    if entry.key == child then return child.value end
    return 24
end
print(run(arg[1]))
