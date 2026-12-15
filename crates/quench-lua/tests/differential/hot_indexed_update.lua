
        local function update(t, k)
            local old = t[k]
            t[k] = old + 1
            return old
        end
        local t = {0, ["1"] = 41}
        for i = 1, 2000 do update(t, 1) end
        print(t[1], t["1"])
        t[1] = nil
        local reads, writes = 0, 0
        setmetatable(t, {
            __index = function() reads = reads + 1; return 7 end,
            __newindex = function(t, k, v)
                writes = writes + 1
                rawset(t, k, v)
            end,
        })
        print(update(t, 1), t[1], reads, writes)
        print(update(t, "1"), t["1"], reads, writes)
        t[2] = 19
        print(t[2], reads, writes)
        t["1"] = nil
        print(rawget(t, "1"), rawget(t, 1))
    