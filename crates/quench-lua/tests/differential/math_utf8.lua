
        print(math.abs(-9), math.floor(-2.3), math.ceil(-2.3), math.tointeger(5.0), math.tointeger(5.5))
        print(math.min(3, -1, 5), math.max(3, -1, 5), math.ult(-1, 1), math.ult(1, -1))
        print(math.fmod(7, 3), math.modf(3.75))
        local s = utf8.char(65, 233, 0x1F600)
        print(utf8.len(s), utf8.codepoint(s, 1, #s))
        local out = {}
        for p, c in utf8.codes(s) do out[#out + 1] = p .. ":" .. c end
        print(table.concat(out, ","))
    