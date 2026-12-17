-- The alias may be the receiver, or another object of the same shape.
local function replace(alias, value)
    alias.next = value
end
local function walk(node, alias, leaf)
    local sum = 0
    for i = 0, 119999 do
        if i == 40000 then replace(alias, 3.125) end
        if i == 80000 then replace(alias, leaf) end
        local value = node.next
        if value == leaf then sum = sum + 1
        elseif value == 3.125 then sum = sum + 2 end
    end
    return sum
end
local leaf = {}
local node = {next = leaf}
print(walk(node, node, leaf))
print(walk(node, {next = leaf}, leaf))
