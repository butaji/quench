
        local n = 0
        local meta = {__close = function(t) print('close', t.i) end}
        while (n < 3 and not false) or n == 4 do
            local x <close> = setmetatable({i=n}, meta)
            n = n + 1
            if n == 2 and x.i == 1 then break end
        end
        repeat
            local x <close> = setmetatable({i=n}, meta)
            n = n + 1
        until n > 3 and x.i == 3
        print(n)
        