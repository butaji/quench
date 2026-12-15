
        local r = 0
        for i = 1, 80 do r = r + (i % 7) end
        local a = 5.0 % 0.0
        local ok = pcall(function() return 5 % 0 end)
        print(-7 % 3, 7 % -3, -7 % -3, 5.5 % 2, -5.5 % 2, ok, a ~= a, math.mininteger % -1, r)
    