
        local co = coroutine.create(function(a, b)
            print("s", a, b, coroutine.isyieldable())
            local r1, r2 = coroutine.yield(a + b, "y1")
            print("r", r1, r2)
            return 99, 100
        end)
        print(coroutine.status(co), coroutine.isyieldable())
        local ok1, x1, x2 = coroutine.resume(co, 3, 4)
        print(ok1, x1, x2, coroutine.status(co))
        local ok2, y1, y2 = coroutine.resume(co, "hi", "there")
        print(ok2, y1, y2, coroutine.status(co))
        local ok3, err = coroutine.resume(co)
        print(ok3, coroutine.status(co))
        local w = coroutine.wrap(function(n) coroutine.yield(n + 1) return n + 2 end)
        print(w(10), w())
    