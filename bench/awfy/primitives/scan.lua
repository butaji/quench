local rounds, size = tonumber(arg[1]), tonumber(arg[2])
if rounds < 0 or size < 1 then error("arguments") end

local flags = {}
for i = 1, size do flags[i] = true end

local count, sum = 0, 0
for r = 1, rounds do
    local changed = (r - 1) % size + 1
    flags[changed] = not flags[changed]
    for slot = 1, size do
        if flags[slot] then
            count = count + 1
            sum = sum + slot
        end
    end
end
print(count, sum)
