local add = assert(load("return function(a, b) return a + b end"))()
if add(2, 3) == 5 then
    print("sum")
end
