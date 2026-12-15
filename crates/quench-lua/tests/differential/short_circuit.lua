
        local calls = 0
        local function hit(v) calls = calls + 1 return v end
        local r1 = false and hit(1)
        local r2 = 0 and hit(2)
        local r3 = "" or hit(3)
        local r4 = nil or hit(4)
        print(r1, r2, r3, r4, calls)
    