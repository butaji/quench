
        local function magnitude(a)
            local i, n = 1, #a + 1
            local sum = 0
            while i <= n do
                local x = a[i] or 0
                if x < 0 then x = -x end
                sum = sum + x
                i = i + 1
            end
            return sum
        end
        print(magnitude({0,-3.0,0,-4.0}), magnitude({0,-3,0,-4}), magnitude({-3.5,0,4,0}))
    