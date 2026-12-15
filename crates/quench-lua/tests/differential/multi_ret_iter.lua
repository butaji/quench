
        local m = { a = 10, b = 20, c = 30 }
        m.b = nil
        local keys, sum = {}, 0
        for k in pairs(m) do keys[#keys + 1] = k end
        table.sort(keys)
        for _, v in pairs(m) do sum = sum + v end

        local function it(_, s)
            if s < 3 then return s + 1, (s + 1) * 10, (s + 1) * 100 end
        end
        local s1, s2, s3 = 0, 0, 0
        for a, b, c in it, nil, 0 do
            s1, s2, s3 = s1 + a, s2 + b, s3 + c
        end
        local function ret3() return 7, 8, 9 end
        local x, y = ret3()
        local u, v
        u, v = ret3()
        print(table.concat(keys, ","), sum, s1, s2, s3, x, y, u, v)
    