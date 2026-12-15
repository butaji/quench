
        local C = {}
        function C:new(v) return setmetatable({ v = v }, { __index = C }) end
        function C:add(a, b) self.v = self.v + a + b return self end
        local o = C:new(10):add(2, 3):add(4, 5)
        print(o.v)
    