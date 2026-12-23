local function choose(n, k) if k == 0 then return 1 end if k == n then return 1 end return choose(n - 1, k - 1) + choose(n - 1, k) end
print(choose(14, 6))
