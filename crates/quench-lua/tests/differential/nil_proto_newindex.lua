
        local P = { x = 10 }
        P.__index = P
        local t = setmetatable({}, P)
        local function rd_x(o) return o.x end
        local function wr_x(o, v) o.x = v end
        t.x = 20
        local before = rd_x(t)
        t.x = nil
        local after_nil = rd_x(t)

        local function rd_foo(o) return o.foo end
        t.foo = 1
        t.foo = nil
        local acc = 0
        for i = 1, 40 do if rd_foo(t) == nil then acc = acc + 1 end end
        P.foo = 99
        for i = 1, 40 do acc = acc + rd_foo(t) end

        local hits, mt = 0, {}
        local o = setmetatable({}, mt)
        for i = 1, 30 do wr_x(o, i); wr_x(o, nil) end
        mt.__newindex = function() hits = hits + 1 end
        for i = 1, 10 do wr_x(o, i) end

        local d = { a = 1 }
        d.b = nil
        local cnt, ok_next = 0, pcall(next, d, "b")
        for _ in pairs(d) do cnt = cnt + 1 end
        print(before, after_nil, acc, hits, o.x, cnt, ok_next)
    