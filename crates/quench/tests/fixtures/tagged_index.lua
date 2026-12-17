-- The zero key is outside the one-based sequence. "2" is distinct from 2.
local values = {10, 20, 30, 40}
local keys = {1, 2, 3, 4}
local function sum()
    local total = 0
    for r = 1, 25000 do
        for i = 1, 4 do total = total + values[keys[i]] end
    end
    return total
end
print(sum())
values[0], values[-1], values["2"], values[2.5] = 11, 12, 13, 14
keys[1], keys[2], keys[3], keys[4] = 0, -1, "2", 2.5
print(sum())
