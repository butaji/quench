
        local function spans()
            local a,b,c,d
            for i=536870911,536870912 do a=i end
            for i=-536870911,-536870912,-1 do b=i end
            for i=-536870912,536870912,268435456 do c=i end
            for i=536870912,-536870912,-268435456 do d=i end
            return a,b,c,d
        end
        local function dynamic(first, last)
            local v
            for i=first,last do v=i end
            return v,math.type(v)
        end
        for j=1,2000 do assert(spans()==536870912) end
        print(spans())
        print(dynamic(1.5,3.5))
        print(dynamic(2147483647,2147483649))
        print(dynamic(9007199254740991,9007199254740993))
    