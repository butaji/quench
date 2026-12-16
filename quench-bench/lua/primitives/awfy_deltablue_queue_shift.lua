-- AWFY DeltaBlue/Havlak primitive: FIFO work list as an array with a moving head index (append, remove_first).
local rounds = tonumber(arg and arg[1]) or 2000000
local store, first, last = {}, 1, 1
local function append(v) store[last] = v last = last + 1 end
local function remove_first()
    local v = store[first]
    store[first] = nil
    first = first + 1
    return v
end
local total = 0
for r = 1, rounds do
    for i = 1, 4 do append(r + i) end
    while first < last do total = (total + remove_first()) % 1000000007 end
    first, last = 1, 1
end
print(total)
