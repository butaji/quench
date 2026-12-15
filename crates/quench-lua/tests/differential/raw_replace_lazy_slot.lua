
        local fn = function() return 3 end
        rawset(_G, "pcall", fn)
        rawset(_G, "math", fn)
        print(rawget(_G, "pcall") == fn, pcall == fn, _G.pcall == fn)
        print(rawget(_G, "math") == fn, math == fn, _G.math == fn)
        print(pcall(), math())
    