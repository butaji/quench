local function classify(value, n)
    local sum = 0
    for i = 1, n do
        local inverted = not value
        if inverted then sum = sum + 1 end
        if not value then sum = sum + 2 end
        if value then sum = sum + 4 end
    end
    return sum
end
local sum = 0
local object = {}
for i = 1, 1000 do
    sum = sum + classify(0, 100) + classify("", 100) + classify(object, 100)
    sum = sum + classify(false, 100) + classify(nil, 100) + classify(-0.0, 100)
end
print(sum)
