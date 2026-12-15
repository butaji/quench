
        local function seen(label, v) io.write(label); return v, true end
        local function f(a, b, c)
            if not (seen('a', a) and (seen('b', b) or not seen('c', c))) then
                print('T')
            elseif a or error('unreachable') then
                print('F')
            end
            print(a and b or c)
        end
        f(nil, 1, 2)
        f(false, true, false)
        f(0, '', true)
        f('', false, false)
        f(true, nil, 0)
        