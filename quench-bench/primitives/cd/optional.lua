local function array(n)
    local t={}
    t.n=n
    return t
end

local function make(init)
    return {storage=init, first=1, last=1}
end

local function visit(v)
    if v.storage==nil then
        v.storage=array(10)
    elseif v.last>v.storage.n then
        v.storage=array(v.storage.n*2)
    end
    v.last=v.last+1
end

local v=make(arg[1] and array(6) or nil)
for i=1,13 do visit(v) end
print(v.storage.n+v.last-v.first)
