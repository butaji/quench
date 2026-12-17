local function alloc(n) local t={} t.n=n return t end
local n = arg[1] and 5 or 3

local first={x=n+17}
local second={x=n+19}
local function add(v,elem)
if v.storage == nil then v.storage=alloc(10) end
v.storage[v.last_idx]=elem;
v.last_idx=v.last_idx+1;
return;
end
local function at(v,i) if v.storage==nil then return nil end if i>v.storage.n then return nil end return v.storage[i] end
local ops={add=add,at=at};
local function owner(a) return setmetatable({storage=alloc(a),first_idx=1,last_idx=1},{__index=ops}) end local v=owner(10);
ops.add(v,first);
ops.add(v,second);
print(ops.at(v,1).x)
