
        local function put(t, i, value) t[i] = value end
        local t = {}
        for i = 1, 2049 do put(t, i, i % 2 == 0) end
        print(#t, t[1], t[2048], t[2049])
        put(t, 9000, "sparse")
        put(t, 17, nil)
        put(t, "17", "named")
        local writes = 0
        setmetatable(t, {__newindex = function(a, k, v)
            writes = writes + 1
            rawset(a, k, v)
        end})
        put(t, 16, 10)
        put(t, 17, 20)
        put(t, 2050, 30)
        put(t, 9000, 40)
        put(t, 0, 50)
        print(writes, t[16], t[17], t["17"], t[2050], t[9000], t[0])
    