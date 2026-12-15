
        local n = 0
        local meta = {__close = function(t, err)
            print(t.id, n, err ~= nil)
            if t.id == 1 then n = n + 1 end
        end}
        local function run(fail)
            repeat
                local first <close> = setmetatable({id=1},meta)
                local last <close> = setmetatable({id=2},meta)
            until (fail and error('test', 0)) or n >= 1
        end
        run(false)
        print(pcall(run,true))
        