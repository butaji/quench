
        local abs = math.abs
        print(abs == math.abs, abs(-42), string.sub("code", 2))
        print(rawget(_G, "\0host:qlua_math_abs"), rawget(_G, "\0host:qlua_str_sub"))
        math.abs = function() return 7 end
        print(abs(-8), math.abs(-8), type(coroutine.wrap), type(utf8.codes))
    