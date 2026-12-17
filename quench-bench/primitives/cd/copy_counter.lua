local n = arg[1] and 5 or 3
local a = {n = n}
for i = 1, n do a[i] = i end
local v = {storage=a,last=n+1};
local b = {n = 2 * v.storage.n}
for i = 1, v.storage.n do b[i] = v.storage[i] end
v.storage = b;
print(v.storage.n)
