
        local nan = 0/0
        if not (nan < 1) and not (nan >= 1) then print('unordered') end
        local meta = {
            __lt = function(a,b) print(a.n,b.n); return 0 end,
            __le = function() error('wrong comparison') end
        }
        local a,b = setmetatable({n=1},meta), setmetatable({n=2},meta)
        if a < b or error('evaluated') then print('taken') end
        if not (a < b) then print('wrong') end
        