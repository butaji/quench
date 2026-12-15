
        local function pair() return 10, 20 end
        local t = { "a", x = 9, "b", [4] = 40, pair() }
        print(t[1], t[2], t.x, t[4], t[3], rawlen(t))
        rawset(t, 1, "A"); rawset(t, "z", 99)
        print(rawget(t, 1), rawget(t, "z"), rawequal(t, t), rawequal(t, {}))
        t["1"] = "named"
        print(t[1], t["1"], rawget(t, "1"), t[1.0])
        rawset(t, "1", "updated")
        print(t[1], t["1"])
        t["1"] = nil
        print(t[1], t["1"])
    