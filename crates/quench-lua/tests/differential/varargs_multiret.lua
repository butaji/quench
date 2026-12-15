
        local function zero() end
        local function three() return 10, 20, 30 end
        local function var(a, ...) print("c", select("#", ...), ...); return a, ... end
        local x, y = zero(), 1
        local p, q, r, s = 1, three()
        local u, v = (three())
        print(x, y, p, q, r, s, u, v)
        local a, b, c, d = var(5, three())
        print(a, b, c, d)
        local function fwd(n, ...) if n == 0 then return ... end return fwd(n - 1, 9, ...) end
        print(fwd(2, three()))
    