
        local total = 0
        for i = 1, 5 do
            local j = 0
            while j < 5 do
                j = j + 1
                if j == 3 then break end
                total = total + i * 10 + j
            end
            if i == 3 then break end
        end
        print(total)
    