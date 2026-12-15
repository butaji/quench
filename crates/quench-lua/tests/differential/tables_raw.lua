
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

do
    local function make(x, y)
        local x = {left=x, right=(y), alias=x}
        return x
    end
    local function single(x) local x = {value=(x)} return x.value end
    print(single(false), single(nil), single(0))
    local a = make(false, nil)
    local b = make(0, "ok")
    print(a.left, a.right, a.alias, b.left, b.right, b.alias)
    local n = 1
    local function bump() n = n + 1 return n end
    local t = {before=n, result=bump(), after=n}
    print(t.before, t.result, t.after)
end
