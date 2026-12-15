
        local function span(stop)
            local a, b
            for i=1,stop,2 do
                a = i * 3 + 1
                if i > 6 then break end
            end
            for i=-1,stop,-2 do
                b = i * 3 - 1
                if i < -6 then break end
            end
            return a,b,math.type(a),math.type(b)
        end
        for j = 1, 2000 do assert(span(5.7) == 16) end
        print(span(4.75))
        print(span(-4.75))
        print(span("5"))
        print(span("-5"))
        print(span(9007199254740993))
        print(span(-9007199254740993))
        print(span(0/0))
        print(span(1/0))
        print(span(-1/0))
    