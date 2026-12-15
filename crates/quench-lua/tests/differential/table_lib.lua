
        local t = { 5, 1, 4, 2, 3 }
        table.sort(t)
        print(table.concat(t, ","))
        table.sort(t, function(a, b) return a > b end)
        table.insert(t, 2, 99)
        local rem = table.remove(t, 3)
        print(rem, table.concat(t, ",", 2, 5))
        local p = table.pack(10, nil, 30)
        print(p.n, table.unpack(p, 1, p.n))
        local dst = { 0, 0, 0 }
        table.move({ 7, 8 }, 1, 2, 2, dst)
        print(dst[1], dst[2], dst[3])
    