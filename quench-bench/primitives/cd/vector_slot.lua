local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local size = 10
    local v = {storage = {n = size}}
    v.storage[1] = 7
    total = total + v.storage[1]
end
print(total)
