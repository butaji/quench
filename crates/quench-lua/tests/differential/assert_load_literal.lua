
        print(assert(load'return function(a,b) return a & b end')()(6,3))
        print(assert(function() return 7 end)() , pcall(assert, nil))
    