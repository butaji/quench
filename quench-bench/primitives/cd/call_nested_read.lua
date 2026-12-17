local function alloc(n) return {n=n} end
local n = arg[1] and 5 or 3
local a = {n = n}
local v = {storage=a,last=n+1}
local function add(v,elem)

return v.storage.n

end
print(add(v,17))
