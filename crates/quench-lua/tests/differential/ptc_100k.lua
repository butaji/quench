
        local function count(n, acc)
            if n == 0 then return acc end
            return count(n - 1, acc + 1)
        end
        local ping, pong
        ping = function(n) if n == 0 then return "ok" end return pong(n - 1) end
        pong = function(n) if n == 0 then return "no" end return ping(n - 1) end
        print(count(100000, 0), ping(100000))
    