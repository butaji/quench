local n = arg[2] and 9 or (arg[1] and 18000 or 0)
local total = 0
for i = 1, n do
    local size = 10
    local v = {storage = {n = size}, last_idx = 1}
    v.storage[v.last_idx] = 7
    v.last_idx = v.last_idx + 1
    total = total + (v.last_idx + v.storage[1])
end
print(total)
