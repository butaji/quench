
        local out = {}
        for i = 1, 6 do
            local a = 0
            for j = 1, i do a = a + i * 10 + j end
            out[i] = a
        end
        local desc = {}
        for i = 5, 1, -2 do
            local acc = 0
            for j = i, 1, -1 do acc = acc + i * 10 + j end
            desc[#desc + 1] = acc
        end
        print(table.unpack(out))
        print(table.unpack(desc))
    