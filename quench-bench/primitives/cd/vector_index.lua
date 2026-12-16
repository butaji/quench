local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local storage = {n = 10}
    storage[1] = 7
    total = total + storage[1]
end
print(total)
