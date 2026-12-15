
        local C = {} C.__index = C
        local o = setmetatable({ n = 1, v = 2 }, C)
        o.n = nil
        function C:get() return self.v end
        local s = 0
        for i = 1, 50 do s = s + o:get() + (o.n or 0) end
        C.n = 7
        for i = 1, 50 do s = s + (o.n or 0) end
        local p = setmetatable({ w = 1 }, C)
        p.w = nil
        C.w = 3
        print(s, o.n, p.w)
    