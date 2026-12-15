
        local t = {}
        local function fill(a, first, last)
            for i = first, last do a[i] = true end
        end
        fill(t, 1, 32769)
        for i = 2, 32768, 2 do t[i] = nil end
        fill(t, 3, 32767)
        for i = 3, 32767 do assert(t[i] == true) end
        print(t[2], t[32768], t[32769], t[32770])
        local seen = {}
        setmetatable(t, {__newindex = function(a, i, v)
            seen[#seen + 1] = i
            rawset(a, i, v)
        end})
        fill(t, 1, 32770)
        print(#seen, seen[1], seen[2], seen[3])
        for i = 4, 32769 do t[i] = nil end
        print(t[3], t[4], t[32769], t[32770])
    