local function alloc(n) return {n=n} end
local n = arg[1] and 5 or 3
local a = {n = n}
for i = 1, n do a[i] = i end
local v = {storage=a,last=n+1};
if v.storage == nil then v.storage = alloc(10) elseif v.last > v.storage.n then
local b = alloc(2 * v.storage.n)
for i = 1, v.storage.n do b[i] = v.storage[i] end
v.storage = b;
end
v.storage[v.last]=17;
v.last=v.last+1;
print(v.last)
