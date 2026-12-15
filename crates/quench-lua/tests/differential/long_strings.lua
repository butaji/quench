
        local a = [=[line1
line2]=]
        local b = "\x41\066\u{43}\z
            D"
        print(#a, a == "line1\nline2", b)
    