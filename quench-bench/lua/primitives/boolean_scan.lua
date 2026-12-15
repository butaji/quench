local n = tonumber(arg and arg[1]) or 0
local flags = {}
local width = 1024
for i = 1, width do flags[i] = i % 3 ~= 0 end
local count = 0
for base = 0, n - 1, width do
    local size = math.min(width, n - base)
    for i = 2, size + 1 do
        if flags[i - 1] then count = count + 1 end
    end
end
print(count)
