
        local function mark(t, k, limit, step)
            while k <= limit do
                t[k - 3] = false
                k = k + step
            end
            return k
        end
        local function strict(t, k, limit, step)
            while k < limit do
                t[k + 2] = true
                k = k + step
            end
            return k
        end
        local t = {}
        for i = 1, 40000 do t[i] = true end
        print(mark(t, 4, 40003, 3), t[1], t[2], t[39997], t[40000])
        for i = 1, 40000 do assert(t[i] == (i % 3 ~= 1)) end
        print(strict(t, 2, 39998, 3), t[4], t[39997], t[40000])
        print(mark(t, 0, 8, 2), t[-3], t[1], t[3], t[5])
        print(mark(t, 4, 6, 0.5), t[1.5], t[2.5])
        print(mark(t, 2147483645, 2147483647, 1), t[2147483644])
        local seen = {}
        local proxy = setmetatable({[1] = true}, {__newindex = function(a, i, v)
            seen[#seen + 1] = i
            if i == 10 then error('stop') end
            rawset(a, i, v)
        end})
        local ok = pcall(mark, proxy, 4, 25, 3)
        print(ok, #seen, seen[1], seen[2], seen[3], proxy[1], proxy[13])
    