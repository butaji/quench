local function plus(x) return x+1 end
local n=40000
local a={}
for i=1,n do a[i]=i end
for i=1,2 do collectgarbage() end
local b={}
for i=1,100000 do b[i]=i end
collectgarbage("restart")
for i=100001,1000000 do b[i]=i end
local x=1
for i=1,40000 do x=plus(x) end
print(a[n],b[1000000],x)
