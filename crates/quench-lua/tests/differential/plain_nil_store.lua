
        local ts = {}
        for i = 1, 6 do ts[i] = { a = i, b = i * 2, c = 3 } end
        for k = 1, 40 do for i = 1, 6 do local t = ts[i]; t.b = nil; t.b = k end end
        for i = 1, 6 do ts[i].b = nil end
        local n = 0
        for i = 1, 6 do for _ in pairs(ts[i]) do n = n + 1 end end
        print(n, ts[1].b, rawget(ts[2], "b"), #ts)
    