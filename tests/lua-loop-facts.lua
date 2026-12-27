require "tests.lib.rest" local function alias(o,p,n) local s=0 for i=1,n do s=s+o.b p.b=i end return s end
local function swap(o,p,n) local s=0 for i=1,n do s=s+o.b o,p=p,o end return s end
local function call(o,f,n) local s=0 for i=1,n do s=s+o.b f(o,i) end return s end
local function kinds(o,n) local s=0 for i=1,n do s=s+o.b if i==50 then o.b=1.5 end if i==70 then o.b="3" end end return s end
local function chain(o,n) local s=0 for i=1,n do s=s+o.q.b if i==30 then o.q={b=100} end end return s end
local function rd(o,n) local s=0 for i=1,n do s=s+o.b end return s end
local function big(o,n) local s=math.maxinteger-5 for i=1,n do s=s+o.b end return s end
local function ups(o) local s=0 while o.b>0 do s=s+o.b o.b=o.b-1 end return s end
local function nested(o,n) local s=0 for i=1,n do for j=1,5 do s=s+o.b*o.a end o.a=i end return s end
local x={a=1,b=2}
print(alias({a=1,b=2},{a=1,b=3},100),alias(x,x,100),swap({b=1},{b=10},101),swap({b=1},{z=1,b=10},101))
print(call({b=1},function(o,i) o.b=i end,100),call({b=1},function(o,i) if i==40 then o.k=3 end end,100),kinds({b=1},100),chain({q={b=3}},100))
print(rd({b=3},100),rd({b=0.5},101),rd(setmetatable({},{__index={b=4}}),10),rd(setmetatable({},{__index=function(t,k) return 7 end}),10),big({b=3},10),ups({b=50}),nested({a=1,b=2},50))
print(pcall(rd,{},3)) print(call({b=1},function(o,i) if i==40 then setmetatable(o,{__index={b=9}}) o.b=nil end end,100))
