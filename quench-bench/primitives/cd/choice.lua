local function capacity(v)
    if v.n > 9 then return 1 end
    return 0
end
local a={}
a.n=6
local b={}
b.n=10.5
local v=arg[1] and a or b
print(capacity(v))
