local function check(write)
    local calls = 0
    local a = setmetatable({}, {__newindex = function(t, k, v)
        calls = calls + 1
        rawset(t, k, v)
    end})
    write(a, true)
    write(a, true)
    print(calls, a[1], a[3])
end
check(function(a) for i = 1, 3 do a[i] = true end end)
check(function(a, v) for i = 1, 3 do a[i] = v end end)
check(function(a) local i = 1 while i <= 3 do a[i] = true i = i + 1 end end)
