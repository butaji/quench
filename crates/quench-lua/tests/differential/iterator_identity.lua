
        local step = ipairs({})
        local code = utf8.codes("a")
        _G["\0host:qlua_ipairs_next"] = false
        _G["\0host:qlua_utf8_next"] = false
        print(step == ipairs({1}), code == utf8.codes("b"))
        for k, v in ipairs({4, 7}) do print(k, v) end
        for k, v in utf8.codes("ab") do print(k, v) end
    