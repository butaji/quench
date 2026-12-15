local n = tonumber(arg and arg[1]) or 0
local function filled()
    local flags = {}
    for i = 1, 1024 do flags[i] = true end
    return flags
end
local count = 0
for base = 0, n - 1, 1024 do
    local flags = filled()
    local size = math.min(1024, n - base)
    if flags[1] and flags[size] and flags[1024] then count = count + size end
end
print(count)
