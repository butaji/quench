local function main()
local function run(o,p,n,f) local s=0 for i=1,n do o.x=o.x+1 if i==f then p.z=i end s=s+o.x end return o.x,s end
local function mk(v) return {x=v,y=1} end
for k=1,60 do run(mk(0),mk(0),200,-1) end
local o=mk(0) local a,s=run(o,o,3000,1500) assert(a==3000 and s==3000*3001//2 and o.z==1500 and o.y==1)

local function alias(o,p,n) for i=1,n do o.x=o.x+1 p.x=p.x+2 end return o.x,p.x end
for k=1,60 do alias(mk(0),mk(0),200) end
local a,b=alias(mk(0),mk(5),1000) assert(a==1000 and b==2005)
o=mk(1) a,b=alias(o,o,1000) assert(a==3001 and b==3001)

local function kinds(o,n,at,v) for i=1,n do if i==at then o.x=v end o.x=o.x+1 end return o.x end
for k=1,60 do kinds(mk(0),200,-1,0) end
assert(kinds(mk(0),1000,500,0.5)==501.5)
assert(kinds(mk(0),1000,500,"7")==508)
assert(math.type(kinds(mk(0),1000,500,2))=="integer")
local ok,e=pcall(kinds,mk(0),1000,500,nil) assert(not ok and e:find("arithmetic on a nil value %(field 'x'%)"),e)
ok,e=pcall(kinds,mk(0),1000,500,{}) assert(not ok and e:find("table value"),e)

local function add(o,n) for i=1,n do o.x=o.x+1 end return o.x end
for k=1,60 do add(mk(0),200) end
assert(add(mk((1<<47)-500),1000)==(1<<47)+500)
assert(add(mk(math.maxinteger-10),20)==math.mininteger+9)
assert(add(mk(0.25),1000)==1000.25)
assert(add({y=1,x=3},1000)==1003)
assert(add({x=1},1000)==1001)
assert(add(setmetatable({},{__index={x=10}}),1000)==1010)
local log=0
local m=setmetatable({y=1},{__index=function() return 1 end,__newindex=function(t,k,v) log=log+v end})
assert(add(m,1000)==1 and log==2000 and rawget(m,"x")==nil)
ok,e=pcall(add,nil,10) assert(not ok and e:find("nil value"),e)

local function turn(o,n,at) for i=1,n do o.x=o.x+1 if i==at then setmetatable(o,{__index=function() return 100 end}) o.x=nil end end return o.x end
for k=1,60 do turn(mk(0),200,-1) end
assert(turn(mk(0),1000,500)==600)
local function gone(o,n) for i=1,n do o.x=o.x+1 if i%100==0 then collectgarbage("step") end end return o.x end
for k=1,60 do gone(mk(0),200) end
assert(gone(mk(0),20000)==20000)
local function many(o,n) for i=1,n do o.x=o.x+1 if i>900 then o["k"..i]=i end end return o.x end
for k=1,60 do many(mk(0),200) end
o=mk(0) assert(many(o,2000)==2000 and o.k2000==2000 and o.k901==901)
local function two(o,n) for i=1,n do o.x=o.x+1 o.y=o.y+o.x%7 end return o.x,o.y end
for k=1,60 do two(mk(0),200) end
a,b=two(mk(0),5000) local w=1 for i=1,5000 do w=w+i%7 end assert(a==5000 and b==w)
-- A write at a place that is known only while running, and a write through a second name of the same table.
local function at(o,k,n) for i=1,n do o.x=o.x+1 o[k]=o.y+1 end return o.x,o.y end
for k=1,60 do at(mk(0),"y",200) end
a,b=at(mk(0),"x",1000) assert(a==2 and b==1)
local function both(o,p,n) for i=1,n do o.x=o.x+1 p.x=p.x+o.x o.y=o.x end return o.x,o.y end
for k=1,60 do both(mk(0),mk(0),200) end
o=mk(1) a,b=both(o,o,10) assert(a==3070 and b==3070)
print("field loop ok")
end main()
-- A boxed integer is a pointer too: a field read on one must not make the compiled code forget that it is a number.
do
  debug.setmetatable(0, { __index = { x = 5 } })
  local function round(o, n) local s = 0 for i = 1, n do s = s + o.x if o ~= t then s = s + (type(o) == "number" and o % 7 or 1) end end return s end
  local p = { x = 1, y = 2 }
  for k = 1, 3000 do round(p, 300) end
  assert(round(p, 10) == 20 and round(3, 10) == 80 and round((1 << 50) + 3, 10) == 50 + 10 * (((1 << 50) + 3) % 7))
  debug.setmetatable(0, nil)
end
-- A program chooses the number in a boxed integer: one that looks like an address is still no table, also while memory is collected.
do
  debug.setmetatable(0, { __index = function() return #tostring({}) > 0 and 5 end })
  local function round(o, n) local s, keep = 0, nil for i = 1, n do s = s + o.x keep = { i, tostring(i) } end return s, keep end
  local p = { x = 1, y = 2 }
  for k = 1, 2000 do round(p, 100) end
  local at = tonumber(string.format("%p", p)) & 0xffffffffffff
  for k = 1, 1500 do
    assert(round((1 << 47) + k * 7919 * 65536 + k * 8, 10) == 50)
    assert(round((5 << 48) + at + (k - 750) * 8, 10) == 50)
  end
  assert(round(p, 10) == 10)
  debug.setmetatable(0, nil)
end
