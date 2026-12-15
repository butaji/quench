
        local A = {} A.__index = A
        function A.get(s) return "A" .. s.v end
        local B = {__index = function(t, k) return k .. "!" end}
        local out = {}
        for i = 1, 30 do
          local t = setmetatable({v = i}, A)
          out[#out + 1] = (i % 10 == 0) and t:get() or nil
        end
        local t = setmetatable({v = 1}, A)
        out[#out + 1] = tostring(setmetatable(t, B) == t) .. t.zz
        out[#out + 1] = tostring(setmetatable(t, nil) == t) .. tostring(getmetatable(t))
        local p = setmetatable({}, {__metatable = "locked"})
        out[#out + 1] = select(2, pcall(setmetatable, p, A))
        out[#out + 1] = tostring((pcall(setmetatable, 5, A)))
        out[#out + 1] = tostring((pcall(setmetatable, {}, 7)))
        out[#out + 1] = tostring(getmetatable(setmetatable({}, A)) == A)
        print(table.concat(out, " | "))
    