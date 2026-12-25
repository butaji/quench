local function digits(m) local t = 0 for i = 0, m do local n = i while n > 0 do t = t + n % 10 n = n // 10 end end return t end
print(digits(3000))
