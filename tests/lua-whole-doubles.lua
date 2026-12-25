local function hash(n) local h = 7.0 for i = 0, n do h = (h * 31.0 + i) % 1000003.0 end return h end
local function neg(n) local s = 0.0 for i = 1, n do s = s - i % 7.0 end return s % 5.0, -s % 5.0, s % -5.0 end
local function gcd(a, b) while b ~= 0 do a, b = b, a % b end return a end
local function z(n) local s = 0.0 for i = 1, n do s = (0.0 - i % 3.0) * 0.0 end return 1 / s end
print(hash(1000), gcd(1071.0, 462.0), gcd(1071, 462), gcd(-9.0, 6.0), z(4)) print(neg(100))
