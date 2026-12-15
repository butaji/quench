
        local band = assert(load'--[[band]] return function (a, b) return a & b end')()
        local rshift = assert(load'return function (a, b) return a >> b end')()
        print(band(0xff, 0x0f), rshift(256, 4), load'return 1' ~= load'return 1')
        print(load'goto nowhere' == nil, load'return +' == nil, load'return load"return 7"'()())
        local load = function(text) return function() return #text end end
        print(load'return 1'())
    