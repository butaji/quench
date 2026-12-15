
        local t = { 10, 20, 30 }
        t[2] = nil
        print(t[1], t[2], t[3], rawlen(t))
        local count = 0
        for k, v in pairs({ a = 1, b = 2, c = 3 }) do count = count + v end
        print(count, next({}))
    