
        print(string.find("hello world", "w%a+"))
        print(string.find("a+b", "+", 1, true))
        print(string.match("k=123; m=456", "(%a+)=(%d+)"))
        print(string.match("(a(b)c)", "%b()"))
        local gm = {} for w in string.gmatch("one two three", "%a+") do gm[#gm + 1] = w end
        local g1, n1 = string.gsub("hello world", "(%a+)", "[%1]")
        local g2, n2 = string.gsub("abc123", "%d+", function(d) return tostring(tonumber(d) * 2) end)
        local g3, n3 = string.gsub("xy", ".", { x = "X" })
        print(table.concat(gm, ","), g1, n1, g2, n2, g3, n3)
    