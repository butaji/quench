-- The two reads must use the logical origin of each wide backing.
local function read(a, b, n)
    local total = 0
    for i = 1, n do
        total = total + a[1] + b[2]
    end
    return total
end
local a, b = {}, {}
for i = 1, 100 do
    a[i] = i
    b[i] = 2 * i
end
print(read(a, b, 100000))
