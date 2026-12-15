
        local function first(s) return s:sub(1, 1), s:len(), s:upper() end
        for i = 1, 8 do print(first("ab" .. i)) end
        local P = setmetatable({}, { __index = function() return nil end })
        print(("x"):rep(3), P.missing)
    