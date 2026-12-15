local function classify(value, n)
    local sum = 0
    if n > 0 then
        n = n - 1
        local inverted = not value
        if inverted then sum = sum + 1 end
        if not value then sum = sum + 2 end
        if value then sum = sum + 4 end
        return sum + classify(value, n)
    end
    return sum
end
local sum = 0
local object = {}
local rounds = 1000
while rounds > 0 do
    rounds = rounds - 1
    sum = sum + classify(0, 100) + classify("", 100) + classify(object, 100)
    sum = sum + classify(false, 100) + classify(nil, 100) + classify(-0.0, 100)
end
print(sum)
