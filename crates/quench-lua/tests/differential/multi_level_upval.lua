
        local function outer(a, ...)
            local b = select("#", ...)
            return function(c)
                return function() return a + b + c end
            end
        end
        print(outer(100, "x", "y", "z")(5)())
    