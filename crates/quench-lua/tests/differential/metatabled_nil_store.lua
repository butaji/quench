
        local P = {} P.__index = P
        function P.new(v) return setmetatable({link = v, v = v}, P) end
        function P:drop() self.link = nil; return self.link end
        local objs, out = {}, {}
        for i = 1, 6 do objs[i] = P.new(i) end
        for k = 1, 40 do for i = 1, 6 do objs[i]:drop(); objs[i].link = k end end
        P.link = "proto"
        for i = 1, 6 do out[#out + 1] = tostring(objs[i]:drop()) end
        local late = P.new(9)
        out[#out + 1] = tostring(late:drop())
        function P:extra() return self.v * 2 end
        out[#out + 1] = tostring(P.new(4):extra())
        local n = 0
        for _ in pairs(objs[1]) do n = n + 1 end
        print(table.concat(out, ","), n, rawget(objs[2], "link"))
    