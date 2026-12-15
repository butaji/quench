
        local function write(t, first, last, step)
            for i = first, last, step do t[i] = true end
        end
        local calls = 0
        local proxy = setmetatable({}, {__newindex = function(t, k, v)
            assert(v and k == calls + 1)
            calls = calls + 1
            rawset(t, k, v)
        end})
        write(proxy, 1, 1500, 1)
        write(proxy, 1500, 1, -1)
        print(calls, proxy[1], proxy[1500])
        local t = {}
        write(t, 1, 10000, 1)
        write(t, 10000, 1, -2)
        write(t, 0, 5, 0.5)
        print(t[0], t[2.5], t[10000], t[10001])
    