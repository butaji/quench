
        for _, name in ipairs({"math", "string", "table", "coroutine", "io", "os", "utf8"}) do
            assert(rawequal(_G[name], package.loaded[name]))
            assert(rawequal(require(name), _G[name]))
        end
        print(rawget(_G, "\0host:qlua_math_abs"), rawget(_G, "\0host:qlua_str_sub"))
        local abs, sub = math.abs, string.sub
        math.abs = function() return 7 end
        print(abs(-42), require("math").abs(-42), sub("abc", 2), ("abc"):sub(2))
        print(("3" + 4), getmetatable("").__index == string)
        print(type(coroutine.wrap), type(io.write), type(os.time), type(utf8.codes))
    