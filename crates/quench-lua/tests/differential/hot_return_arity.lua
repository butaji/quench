
        local function run(t, n)
            for i = 1, 8 do
                t[i] = t[i] + n
            end
            if n < 0 then return nil end
        end
        local t = {0,0,0,0,0,0,0,0}
        for i = 1, 2000 do run(t, 1) end
        print(select('#', run(t, 1)), select('#', run(t, -1)))
        print(t[1], t[8], select('#', run(t, 0)))
    