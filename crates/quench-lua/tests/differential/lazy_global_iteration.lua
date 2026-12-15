
        local found = {}
        for k, v in pairs(_G) do
            if k == "pcall" or k == "xpcall" or k == "math" or k == "io" then
                assert(found[k] == nil)
                found[k] = v
            end
        end
        for _, k in ipairs({"pcall", "xpcall", "math", "io"}) do
            print(k, type(found[k]), found[k] == rawget(_G, k))
        end
    