local function primes(n) local c = 0 for i = 2, n do local p, d = 1, 2 while d * d <= i do if i % d == 0 then p = 0 break end d = d + 1 end c = c + p end return c end
print(primes(3000))
