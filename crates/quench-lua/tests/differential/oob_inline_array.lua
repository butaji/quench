
        local empty, one = {}, { 10 }
        local nils = 0
        for i = 1, 40 do
            if empty[0] == nil and empty[1] == nil and one[0] == nil and one[2] == nil and one[-1] == nil then
                nils = nils + 1
            end
        end
        local fallback = setmetatable({ 10 }, { __index = function(_, k) return k * 100 end })
        local sum = 0
        for i = 1, 40 do
            sum = sum + fallback[0] + fallback[1] + fallback[2]
        end
        print(nils, sum)
    