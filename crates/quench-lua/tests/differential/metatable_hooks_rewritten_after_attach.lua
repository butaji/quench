
        local M = {} M.__index = M
        function M.f() return "m" end
        local N = {} function N.f() return "n" end
        local out = {}
        for i = 1, 20 do out[#out + 1] = setmetatable({}, M).f() end
        M.__index = N
        out[#out + 1] = setmetatable({}, M).f()
        M.__index = function(t, k) return k .. "?" end
        out[#out + 1] = setmetatable({}, M).g
        local log = {}
        M.__newindex = function(t, k, v) log[#log + 1] = k end
        local t = setmetatable({}, M)
        t.a = 1
        rawset(M, "__newindex", nil)
        local u = setmetatable({}, M)
        u.b = 2
        rawset(M, "__index", M)
        out[#out + 1] = setmetatable({}, M).f()
        print(table.concat(out, ","), table.concat(log, ","), rawget(t, "a"), rawget(u, "b"))
    