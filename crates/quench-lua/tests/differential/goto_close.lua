
        local closed = 0
        do
            local x <close> = setmetatable({}, { __close = function() closed = closed + 1 end })
            goto out
        end
        ::out::
        print(closed)
    