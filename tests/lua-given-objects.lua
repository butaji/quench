-- An object given away in a rare arm keeps its identity: what is written through the other name is seen.
local box={}
local function f(n) local s=0 for i=1,n do
  local v={x=i,y=s}
  if i%7==0 then box.v=v; box.v.x=5 end
  if i%11==0 then box.v=v; local w=box.v; w.y=3 end
  s=(v.x*3+v.y)%1000003 end return s end
local function g(n) local s=0 for i=1,n do
  local v={x=i,y=s}
  if i%5==0 then box.v=v end
  box.v=box.v or v
  local w=box.v; w.x=w.x+1
  s=(v.x*3+v.y)%1000003 end return s end
local function h(n) local s=0 for i=1,n do
  local v={x=i,y=s}
  local p={v=v,k=1}
  if i%3==0 then box.v=p end
  p.v.x=p.v.x+2
  s=(v.x*3+v.y+p.k)%1000003 end return s, box.v.v.x end
print(f(200000)); print(g(200000)); print(h(200000))
-- An arm that only writes to an object that the other arm makes has no object to write to.
local function filled(n) local a = {}; for i = 1, n do a[i] = true end; return a end
print(#filled(3), #filled(4), #filled(100), filled(5)[5])
