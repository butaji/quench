
        local function build()
            local a = {}
            for i = 1, 97 do a[i] = i end
            local b = {}
            for i = 1, 53, 1 do b[i] = false end
            local c = {}
            for i = 1, 33 do c[i] = #c end
            return #a + a[97] + #b + c[33], b[1], b[53], b[54]
        end
        for i = 1, 1000 do assert(build() == 279) end
        print(build())
    