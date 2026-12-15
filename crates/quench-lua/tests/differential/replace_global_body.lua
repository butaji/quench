
        local fn = function() return "replaced" end
        pcall = fn
        rawset(_G, "xpcall", nil)
        print(rawget(_G, "pcall") == fn, pcall(), type(xpcall))
    