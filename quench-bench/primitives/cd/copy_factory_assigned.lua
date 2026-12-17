local function alloc(n) local t={} t.n=n return t end
local n = arg[1] and 5 or 3
local a = {n = n}
for i = 1, n do a[i] = i end
local v = {storage=a,last=n+1};
if v.last > v.storage.n then
local b = alloc(2 * v.storage.n)
for i = 1, v.storage.n do b[i] = v.storage[i] end
v.storage = b;
end
print(v.storage.n)
