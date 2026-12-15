
        local t = {1, 2, 3, x=1, y=2, z=3}
        local sum = 0
        for k, v in pairs(t) do
            sum = sum + v
            t[k] = nil
        end
        print(sum, next(t))
    