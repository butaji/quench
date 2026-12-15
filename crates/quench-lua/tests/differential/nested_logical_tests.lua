
        local function seen(label, v) io.write(label); return v, true end
        local function f(a, b, c)
            if not (seen('a', a) and (seen('b', b) or not seen('c', c))) then
                print('T')
            elseif a or error('unreachable') then
                print('F')
            end
            print(a and b or c)
            print((seen('a', a) and seen('b', b)) or seen('c', c))
            print((seen('a', a) or seen('b', b)) and seen('c', c))
            print(not seen('a', a) or seen('b', b))
        end
        f(nil, 1, 2)
        f(false, true, false)
        f(0, '', true)
        f('', false, false)
        f(true, nil, 0)
        