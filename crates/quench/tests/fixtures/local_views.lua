local function walk(initial, next_values)
    local values = initial
    local function replace() values = next_values end
    local total = 0
    for run = 1, 24 do
        for i = 1, 1000 do total = total + values[(i % 2) + 1].n end
        replace()
    end
    return total
end
local a, b = {{n=1}, {n=3}}, {{n=4}, {n=6}}
local proxy = setmetatable({}, { __index = {{n=9}, {n=7}} })
print(walk(a, b), walk(b, a), walk(a, proxy))

local function changing()
    local values = a
    local function change(i)
        if i == 15001 then values = b end
    end
    local total = 0
    for i = 1, 30000 do
        change(i)
        total = total + values[(i % 2) + 1].n
    end
    return total
end
print(changing())
