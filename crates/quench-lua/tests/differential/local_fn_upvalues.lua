
        local function fib(n) if n < 2 then return n end return fib(n - 1) + fib(n - 2) end
        local even, odd
        even = function(n) if n == 0 then return true end return odd(n - 1) end
        odd = function(n) if n == 0 then return false end return even(n - 1) end
        local function make_acc(init)
            local x = init
            return function(d) x = x + d return x end
        end
        local a1, a2 = make_acc(10), make_acc(20)
        print(fib(10), even(14), odd(14), a1(3), a1(4), a2(5))
    