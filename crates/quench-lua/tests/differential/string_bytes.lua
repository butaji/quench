
        local s = "a\0b\255c"
        print(#s, s:byte(1, -1))
        print("abc" < "abd", "a\0b" < "a\1b", "\255" > "\1")
        print(("ha"):rep(3, "-"), ("abcdef"):sub(2, -2), ("abc"):reverse())
        print(("AbC12"):lower(), ("AbC12"):upper(), string.char(65, 0, 66):len())
    