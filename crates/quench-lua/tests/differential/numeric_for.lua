
        local s1 = 0 for i = 1, 5 do s1 = s1 + i end
        local s2 = 0 for i = 5, 1, -2 do s2 = s2 + i end
        local s3 = 0 for i = 10, 1 do s3 = s3 + 1 end
        local s4 = 0 for x = 0.0, 1.0, 0.5 do s4 = s4 + x end
        local cnt = 0 for i = math.maxinteger - 2, math.maxinteger do cnt = cnt + 1 end
        print(s1, s2, s3, s4, cnt)
        local function probe(a, b, step)
            local seen = 0
            for i = a, b, step do
                seen = seen + 1
                print(i)
                if seen == 4 then break end
            end
            print(seen)
        end
        probe(math.maxinteger, math.mininteger, math.mininteger)
        probe(math.mininteger, math.maxinteger, math.maxinteger)
        probe(math.mininteger, math.maxinteger, 1)
        probe(math.maxinteger, math.mininteger, -1)
        probe(math.mininteger, math.maxinteger, -1)
