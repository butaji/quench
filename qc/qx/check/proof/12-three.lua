local zero, one, two
function zero(n) if n == 0 then return 0 end return one(n - 1) end
function one(n) if n == 0 then return 1 end return two(n - 1) end
function two(n) if n == 0 then return 2 end return zero(n - 1) end
print(zero(10000))
