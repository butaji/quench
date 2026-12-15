
        local sum = 0
        for i = 1, 10 do
            if i == 4 then goto skip end
            if i == 8 then break end
            sum = sum + i
            ::skip::
        end
        local x = 0
        repeat
            local done = x >= 3
            x = x + 1
        until done
        print(sum, x)
    