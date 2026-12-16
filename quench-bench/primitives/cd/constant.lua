local function make(limit)
    return function(value)
        return value < limit
    end
end
local test = make(1000003)
local n = arg[1] and 2000000 or 0
local offset = arg[2] and 5 or 0
local total = 0
for i = 1, n do
    if test(i + offset) then total = total ~ i end
end
print(total)
