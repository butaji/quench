local function alloc(n) return {n=n} end
local n = arg[1] and 5 or 3
local a = {n = n}
local v = {storage=a,last=n+1};
local function add(v,elem)
if v.storage == nil then v.storage = alloc(10) elseif v.last > v.storage.n then
local b = alloc(2 * v.storage.n)
local t=v.storage[1];
v.storage = b;
end
return v.last;
end
print(add(v,17))
