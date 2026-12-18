local a = 9223372036854775807
local b = a + 1
print(b, b - 1, a * 2)
local x = 2.5
local y = x * 4 - 1.0
print(y, x + y)
local t = {}
t[1] = 10
local v = t[1] + 5
print(v)
local acc = 0
for i = 1, 10 do acc = acc + i * i end
print(acc)
local k = 3
k = k + 0.5
print(k, k == 3.5)
for j = -3, 2, 1 do io.write(j, " ") end
print()
print(1 < 2, 2 <= 2, 3 == 3, 1.5 < 2)
