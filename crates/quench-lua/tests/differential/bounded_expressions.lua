
        local function show(a) print(math.type(a), a) end
        for i = -1, 1 do
            show(i * 0)
            show(0 * i)
            show((i + 1) * (i - 1))
            show((i + 2147483647) + 1)
            show(i - 2147483647)
            show((i + 1) * 0.5)
            show((i * 536870912) * 8)
            show((i > 0 and i or -1) + 1)
            do local i = 2.0; show(i + 1) end
        end
        for j = 3, 1, -1 do
            for k = -1, 1 do show(j * k + 1) end
        end
        for n = 1, 2 do
            local function captured() return n + 1 end
            show(captured())
        end
    