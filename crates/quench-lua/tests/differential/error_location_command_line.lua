
        local ok, msg = pcall(function() error("x") end)
        print(ok, msg)
        print(pcall(function() error("lvl0", 0) end))
    