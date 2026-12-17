local n = arg[1] and 5 or 3;
local a = {n=10};
local b = {n=10};
a[n] = n;
b[n] = a[n];
print(b[n]);
