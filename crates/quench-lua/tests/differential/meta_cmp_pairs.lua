
        local mt = {
            __concat = function(a, b) return a.s .. ":" .. b.s end,
            __len = function(a) return #a.s + 100 end,
            __eq = function(a, b) return a.n == b.n end,
            __lt = function(a, b) return a.n < b.n end,
            __le = function(a, b) return a.n <= b.n end,
            __tostring = function(a) return "Obj(" .. a.s .. ")" end,
            __metatable = "locked",
        }
        local a = setmetatable({ s = "hi", n = 2 }, mt)
        local b = setmetatable({ s = "ok", n = 3 }, mt)
        local c = setmetatable({ s = "dup", n = 2 }, mt)
        print(a .. b, #a, a == c, a == b, a < b, a <= c, a <= b, tostring(a), getmetatable(a))
        local pt = setmetatable({ 10, 20 }, { __pairs = function() local i = 0 return function() i = i + 1 if i <= 2 then return i, i * 5 end end end })
        for k, v in pairs(pt) do print(k, v) end
    