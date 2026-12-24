local a, b = 0, 0
for i = 1, 20000 do b = b + a; a = a + i end
print(b)
