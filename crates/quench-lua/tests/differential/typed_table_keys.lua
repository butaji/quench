
        local t = {11, 22, 33}
        rawset(t, "1", 44)
        print(t[1], t[1.0], t["1"], rawget(t, "1"))
        local keys = {1, "1", 2, "2", 0, "0", 1.5, false}
        for i = 1, 512 do
            local key = keys[1 + (i - 1) % #keys]
            t[key] = (t[key] or 0) + i
            if i % 11 == 0 then t[key] = nil end
        end
        for _, key in ipairs(keys) do print(type(key), key, rawget(t, key)) end
        local u = setmetatable({7}, {
            __index = function(_, k) return type(k) end,
            __newindex = function(o, k, v) rawset(o, k, v + 1) end
        })
        print(u[1], u["1"], u[2], u["2"])
        u["1"] = 9
        print(u[1], u["1"])
        u["1"] = nil
        print(u[1], u["1"])
    