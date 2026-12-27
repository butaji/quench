local rounds, size = tonumber(arg[1]), tonumber(arg[2])
if rounds < 0 or size < 1 then error("arguments") end

local count = 0
for r = 1, rounds do
    local flags = {}
    for i = 1, size do flags[i] = true end
    if flags[(r - 1) % size + 1] then count = count + #flags end
end
print(count)
