
        local pass = assert(load("return ..."))
        print(pass(1, nil, 3))
        print(pass(2))
        local counter = assert(load([[
          local n = ...
          return function() n = n + 1; return n end
        ]]))
        local a, b = counter(10), counter(20)
        print(a(), b(), a(), b())
        local function nested(i)
            if i == 0 then return 42 end
            local ok, n = pcall(nested, i-1)
            assert(ok)
            return n+1
        end
        print(pcall(nested, 4))
    