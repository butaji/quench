
        local function tail() print("tail"); return nil, 13 end
        local function run()
            local guard <close> = setmetatable({}, {__close=function() print("close") end})
            return 11, tail()
        end
        print(run())
    