local function gcd(a, b) if a == b then return a end if a < b then return gcd(a, b - a) end return gcd(a - b, b) end
print(gcd(1000003, 97))
