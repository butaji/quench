local x = 1.0
for i = 1, 200000 do x = 0.5 * (x + 2.0 / x) end
print(math.floor(1000.0 * x))
