
        local ok1, r1 = xpcall(function(x) return x + 1, x + 2 end, function(e) return "err:" .. e end, 10)
        local ok2, r2 = xpcall(function() error("boom", 0) end, function(e) return "caught:" .. e end)
        local ok3, r3 = xpcall(function() error("first", 0) end, function() error("second", 0) end)
        print(ok1, r1, ok2, r2, ok3, r3)
    