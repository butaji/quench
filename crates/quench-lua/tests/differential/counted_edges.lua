
        local function check(first, last, step)
            local expected, count = first, 0
            local slots = {}
            for i = first, last, step do
                assert(i == expected and math.type(i) == math.type(first))
                count = count + 1
                slots[count % 31 + 1] = {i}
                expected = expected + step
            end
            print(count, expected)
        end
        check(1, 50000, 1)
        check(50000, 1, -3)
        check(2147483646, 2147483650, 1)
        check(-2147483647, -2147483650, -1)
        check(1.0, 3.0, 0.5)
    