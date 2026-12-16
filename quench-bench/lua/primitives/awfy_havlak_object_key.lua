-- AWFY Havlak/DeltaBlue primitive: read and write a hash table keyed by object identity instead of a string or number.
local rounds = tonumber(arg and arg[1]) or 20000
local keys = {}
for i = 1, 512 do keys[i] = {hash = i} end
local map = {}
for i = 1, 512 do map[keys[i]] = i end
local sum = 0
for r = 1, rounds do
    for i = 1, 512 do
        local k = keys[(i * 7 + r) % 512 + 1]
        map[k] = map[k] + 1
        sum = (sum + map[k]) % 1000000007
    end
end
print(sum)
