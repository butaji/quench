local rep = string.rep
assert(rep("x", -1, "!") == "")
assert(rep("a", 1, "long separator") == "a")
assert(rep("", 4, "xy") == "xyxyxy")
assert(rep("", 3, "") == "")
for _, s in ipairs({"a", "ab", "\0\255", "123456789"}) do
    for _, sep in ipairs({"", "-", "abcdefgh", "\255\0"}) do
        local expected = ""
        for n = 1, 19 do
            if n > 1 then expected = expected .. sep end
            expected = expected .. s
            assert(rep(s, n, sep) == expected)
        end
    end
end
local count = tonumber(arg[1]) or 2
for i = 1, count do
    local t = rep(string.char(i), 1048576)
    assert(#t == 1048576 and t:byte(1) == i and t:byte(-1) == i)
end
print("repeat ok")
