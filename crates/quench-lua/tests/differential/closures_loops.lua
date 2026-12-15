
        local fns = {}
        for i = 1, 4 do fns[i] = function(d) return i + d end end
        local wfns, w = {}, 1
        while w <= 3 do local c = w * 10; wfns[w] = function() return c end; w = w + 1 end
        local rfns, r = {}, 1
        repeat local k = r * 100; rfns[r] = function() return k end; r = r + 1 until r > 2
        local gfns = {}
        for idx, val in ipairs({"x", "y"}) do gfns[idx] = function() return idx .. val end end
        print(fns[1](0), fns[4](0), wfns[1](), wfns[3](), rfns[1](), rfns[2](), gfns[1](), gfns[2]())
    