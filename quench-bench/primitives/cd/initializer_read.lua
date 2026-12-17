local function get(v)
    return v.storage.n
end
local v = {storage = {n = arg[1] and 11 or 10}}
local result = 0
for i = 1, 4 do result = get(v) end
print(result)
