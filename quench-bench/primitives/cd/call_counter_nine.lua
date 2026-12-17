local function alloc(n) local t={} t.n=n return t end
local n = arg[1] and 5 or 3
local a = alloc(n)
local e={x=n+17}
local v = {storage=a,last=n+1};
local function add(v,elem)
v.last=v.last+1;
return;
end
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
add(v,e);
print(v.last)
