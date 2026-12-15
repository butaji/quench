
        local co = coroutine.create(function()
            local ok, v = pcall(function()
                for i, x in ipairs({10, 20}) do
                    coroutine.yield(i * 100 + x)
                end
                return 777
            end)
            return ok, v
        end)
        print(coroutine.resume(co))
        print(coroutine.resume(co))
        print(coroutine.resume(co))
        local co2 = coroutine.create(function()
            return xpcall(function() coroutine.yield("mid") error("boom") end, function(e) return "handled:" .. tostring(e) end)
        end)
        print(coroutine.resume(co2))
        print(coroutine.resume(co2))
    