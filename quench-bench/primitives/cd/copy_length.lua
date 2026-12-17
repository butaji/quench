local n = arg[1] and 5 or 3
local a = {n = n}
for i = 1, n do a[i] = i end
local b = {n = 2 * a.n}
for i = 1, a.n do b[i] = a[i] end
a = b
print(a[n])
