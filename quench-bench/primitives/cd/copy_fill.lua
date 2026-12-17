local n = arg[1] and 5 or 3;
local a = {n=10};
local b = {n=10};
for i = 1, n do a[i] = i end
for i = 1, n do b[i] = a[i] end
print(b[1]);
