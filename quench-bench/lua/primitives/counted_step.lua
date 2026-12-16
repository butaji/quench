local size, rounds = tonumber(arg and arg[1]) or 0, tonumber(arg and arg[2]) or 1
local total = 0
for _ = 1, rounds do
    local count = 0
    for i = 2, size do count = count + 1 end
    total = total + count
end
print(total)
