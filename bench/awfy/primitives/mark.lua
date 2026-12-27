local rounds, i = tonumber(arg[1]), tonumber(arg[2])
local size = 5000
if i < 2 then error("stride") end
local flags = {}
for k = 1, size do flags[k] = true end
for r = 1, rounds do
    local k = i + i
    while k <= size do
        flags[k - 1] = false
        k = k + i
    end
end
local count, sum = 0, 0
for slot = 1, size do
    if not flags[slot] then
        count = count + 1
        sum = sum + slot
    end
end
print(count, sum)
