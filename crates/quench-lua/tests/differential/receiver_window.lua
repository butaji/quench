
        local count = 0
        local t = { key = 7 }
        function t:pair(a, b) return self.key, a, b end
        local function receiver()
            count = count + 1
            return t
        end
        local function replace()
            t = { key = 9, pair = t.pair }
            return t.key
        end
        local function values() return 11, 12 end
        print(receiver():pair(replace(), 10))
        print(receiver():pair(values()))
        local function invoke(f, x, y)
            local a, b = f(x, y)
            return f(b, a)
        end
        local function swap(a, b) return b, a end
        for i = 1, 20 do
            local a, b = invoke(swap, i, i + 1)
            assert(a == i and b == i + 1)
        end
        print(count)
    