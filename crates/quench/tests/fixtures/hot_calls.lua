-- A straight-line integer body large enough to amortize native entry.
local function advance(x)
    x = (x + 1) * 2 - 1
    x = (x + 2) * 2 - 2
    x = (x + 3) * 2 - 3
    x = (x + 4) * 2 - 4
    x = (x + 5) * 2 - 5
    x = (x + 6) * 2 - 6
    x = (x + 7) * 2 - 7
    x = (x + 8) * 2 - 8
    x = (x + 9) * 2 - 9
    x = (x + 10) * 2 - 10
    x = (x + 11) * 2 - 11
    x = (x + 12) * 2 - 12
    x = (x + 13) * 2 - 13
    x = (x + 14) * 2 - 14
    x = (x + 15) * 2 - 15
    x = (x + 16) * 2 - 16
    x = (x + 17) * 2 - 17
    x = (x + 18) * 2 - 18
    x = (x + 19) * 2 - 19
    x = (x + 20) * 2 - 20
    x = (x + 21) * 2 - 21
    x = (x + 22) * 2 - 22
    x = (x + 23) * 2 - 23
    x = (x + 24) * 2 - 24
    return x
end

local sum = 0
for i = 1, 5000 do sum = sum + advance(i) end
print(sum)
