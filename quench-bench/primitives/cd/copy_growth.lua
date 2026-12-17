local n = arg[1] and 5 or 3
local a = {n = n}
for i = 1, n do a[i] = i end
local b = {n = 2 * n}
for i = 1, n do b[i] = a[i] end
a = b
print(a[n])
