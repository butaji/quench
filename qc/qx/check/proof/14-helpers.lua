local function square(x) return x * x end
local function norm(a, b) return square(a) + square(b) end
local function far(n) if n < 1 then return 0 end return norm(n, n + 1) + far(n - 1) end
print(far(50))
