local function alloc(n) local t={} t.n=n return t end
local n = arg[1] and 5 or 3
local a = alloc(10)
local first={x=n+17}
local second={x=n+19}
local v = {storage=a,first_idx=1,last_idx=n+1};
local function add(v,elem)
if v.storage == nil then v.storage=alloc(10) end
v.storage[v.last_idx]=elem;
v.last_idx=v.last_idx+1;
return;
end
add(v,first)
add(v,second);
print(v.storage[n+1].x)
