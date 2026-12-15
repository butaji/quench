
        local forwarded = setmetatable({}, {__index = _G})
        local hidden = setmetatable({}, {__index = function() error("unexpected hook") end})
        for _, name in ipairs({"math", "table", "utf8", "coroutine", "string", "os", "io"}) do
            assert(rawget(hidden, name) == nil)
            local export = rawget(package.loaded, name)
            assert(type(export) == "table" and export == forwarded[name])
            assert(export == _G[name] and export == require(name))
        end
        print(math.floor(5.1), table.concat({"a","b"}), utf8.len("hello"), string.upper("ab"))
    