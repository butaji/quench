local methods = {}
-- Keep the first store indirect so this exercises the sequence-backed case.
local alias = methods
function alias:value(i) return i end
local function sum(n)
    local total = 0
    for i = 1, n do
        total = total + 1
        total = total + methods:value(i)
    end
    return total
end
local result = 0
for _ = 1, 60 do result = result + sum(2000) end
print(result)
