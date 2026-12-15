
        local proto = { a = 11 }
        local log = {}
        local t = setmetatable({}, {
            __index = proto,
            __newindex = function(tbl, k, v) log[#log + 1] = tostring(k) .. "=" .. tostring(v); rawset(tbl, k, v) end,
            __call = function(_, x, y) return x * 10 + y end,
        })
        t.b = 22
        print(t.a, t.b, t(3, 4), log[1])
        local backing = {}
        local proxy = setmetatable({}, { __index = function(_, k) return backing[k] or k .. "!" end, __newindex = backing })
        proxy.k = 77
        print(proxy.k, proxy.miss, backing.k)
    