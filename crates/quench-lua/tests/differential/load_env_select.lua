
        local env = { x = 10, mul = function(a, b) return a * b end }
        local fn = assert(load("return mul(x, 3)", "=(mem)", "t", env))
        print(fn())
        print(select("#", 1, nil, 3), select(2, "a", "b", "c"), select(-1, 10, 20, 30))
        print(tonumber("ff", 16), tonumber("1010", 2), tonumber("bad"))
        local ok, res = pcall(error, { code = 7 })
        print(ok, res.code)
    