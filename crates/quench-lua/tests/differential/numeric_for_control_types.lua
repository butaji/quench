
        local function probe(start,limit,step)
            local n=0
            for i=start,limit,step do
                n=n+1
                print(math.type(i), i==i and i or "nan")
                if n == 3 then break end
            end
            print("count",n)
        end
        probe("1", 2, 1)
        probe(1, 2, "1")
        probe(1, "2", 1)
        probe(1, 2.75, 1)
        probe(1.0, 2.75, 1)
        probe(1.0, 0/0, 1)
        probe(1.0, 0/0, -1)
        probe(0/0, 2, 1)
        probe(1, 2, 0/0)
        probe(3, 2, 0/0)
    