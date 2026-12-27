local rounds, size = tonumber(arg[1]), tonumber(arg[2])

local function fill(n)
    local flags = {}
    for i = 1, n do flags[i] = true end
    return flags
end

local count = 0
for _ = 1, rounds do
    local flags = fill(size)
    for i = 1, size do
        if flags[i] then count = count + 1 end
    end
end
print(count)
