local n = tonumber(arg and arg[1]) or 0
local flags = {}
local width = 1024
for i = 1, width do flags[i] = true end
for base = 0, n - 1, width do
    local size = math.min(width, n - base)
    for step = 2, 5 do
        local k = step + step
        while k <= size do
            flags[k - 1] = false
            k = k + step
        end
    end
end
local count = 0
for i = 1, width do
    if flags[i] then count = count + 1 end
end
print(count)
