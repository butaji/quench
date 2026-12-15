
        local closed = 0
        local cls = setmetatable({}, { __close = function() closed = closed + 1 end })
        local function iter()
            local i = 0
            return function(_, _)
                i = i + 1
                if i <= 2 then return i, i * 10 end
            end, nil, nil, cls
        end
        for k, v in iter() do print(k, v) end
        print("closed", closed)
    