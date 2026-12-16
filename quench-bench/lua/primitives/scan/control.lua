-- Matched controls for boolean_scan. Select the loop outside the measured elements.
local n, mode = tonumber(arg[1]), arg[2]
local flags, width = {}, 1024
local short = mode == "short"
local divisor = mode == "all" and width + 1 or 3
for i = 1, width do flags[i] = short or i % divisor ~= 0 end
local count = 0
for base = 0, n - 1, width do
    local size = math.min(width, n - base)
    if mode == "count" then
        for i = 1, size do count = count + 1 end
    else
        for i = 1, size do
            if flags[i] then count = count + 1 end
        end
    end
end
print(count)
