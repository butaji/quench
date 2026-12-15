
        local a, b = 1, 2
        a, b = b, a
        local t = { 10, 20 }
        local i = 1
        i, t[i] = 2, 99
        print(a, b, i, t[1], t[2])
    