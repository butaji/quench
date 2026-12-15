
        local P = { x = 10 }
        P.__index = P
        local t = setmetatable({ x = nil, y = nil }, P)
        local r1, r2 = t.x, t.y
        P.y = 77
        local r3 = t.y

        local fn_mt = setmetatable({ k = nil }, { __index = function(_, k) return "fn_" .. k end })
        local r4 = fn_mt.k

        local mt = {}
        mt.__index = mt
        function mt:bump(d) self.v = self.v + d; return self.v end
        local acc = 0
        for i = 1, 50 do
            local rec = setmetatable({ v = i }, mt)
            acc = acc + rec:bump(2)
        end

        local top = 42
        local function tick(d)
            local y = (top * 3 + d) % 1000
            top = y
            return y
        end
        local s = 0
        for i = 1, 50 do s = s + tick(i) end
        print(r1, r2, r3, r4, acc, top, s)
    