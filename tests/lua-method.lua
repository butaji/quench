require "tests.lib.rest" local function eq(a,b,m) if a~=b then error((m or '')..' got '..tostring(a)..' want '..tostring(b),2) end end
local A={} A.__index=A function A.new() return setmetatable({v=1},A) end
function A:f() return 'Af' end function A:g() return 'Ag' end function A:h() return 'Ah' end
local B=setmetatable({}, {__index=A}) B.__index=B
local function callf(o) return o:f() end
local function callg(o) return o:g() end
local function callh(o) return o:h() end
local a,b=setmetatable({v=1},A),setmetatable({v=1},B)
for i=1,5 do eq(callf(a),'Af') eq(callf(b),'Af') eq(callg(b),'Ag') eq(callh(b),'Ah') end
function A:f() return 'Af2' end eq(callf(a),'Af2') eq(callf(b),'Af2')
function B:f() return 'Bf' end for i=1,3 do eq(callf(a),'Af2') eq(callf(b),'Bf') end
B.f=nil for i=1,3 do eq(callf(b),'Af2') end
rawset(B,'f',function() return 'raw' end) for i=1,3 do eq(callf(b),'raw') end
rawset(B,'f',nil) eq(callf(b),'Af2')
A.g=nil eq(pcall(callg,b),false) function A:g() return 'Ag3' end eq(callg(b),'Ag3')
local C={h=function() return 'Ch' end,f=function() return 'Cf' end,g=function() return 'Cg' end}
local mb=getmetatable(B) mb.__index=C for i=1,3 do eq(callh(b),'Ch') eq(callf(b),'Cf') eq(callh(a),'Ah') end
mb.__index=A eq(callh(b),'Ah')
setmetatable(B,{__index=C}) for i=1,3 do eq(callh(b),'Ch') end
setmetatable(B,nil) eq(pcall(callh,b),false)
setmetatable(B,{__index=A}) for i=1,3 do eq(callh(b),'Ah') end
B.__index=C for i=1,3 do eq(callh(b),'Ch') end B.__index=B eq(callh(b),'Ah')
for i=1,3 do eq(callh(b),'Ah') end b.h=function() return 'own' end eq(callh(b),'own') b.h=nil eq(callh(b),'Ah')
setmetatable(b,A) eq(callh(b),'Ah') setmetatable(b,{__index=C}) eq(callh(b),'Ch')
local c=setmetatable({v=1},{__index=function(t,k) return function() return k end end}) for i=1,3 do eq(callh(c),'h') eq(callh(a),'Ah') end
for i=1,40 do A['x'..i]=function() return i end end for i=1,3 do eq(callh(a),'Ah') end function A:h() return 'dict' end eq(callh(a),'dict') 
local D={} D.__index=D function D:f() return 1 end local d=setmetatable({},D) for i=1,3 do eq(callf(d),1) end
for i=1,40 do D['x'..i]=i end D.f=function() return 2 end eq(callf(d),2)
local W={} W.__index=W function W:f() return 1 end local w=setmetatable({},W) for i=1,3 do eq(callf(w),1) end
setmetatable(W,{__mode='k'}) W.f=function() return 2 end eq(callf(w),2)
local P={n=0} P.__index=P function P:f() return self.n end local ps={} for i=1,20 do ps[i]=setmetatable({n=i},{__index=P}) end
for r=1,3 do for i=1,20 do eq(callf(ps[i]),i) end end P.f=function() return 'p' end for i=1,20 do eq(callf(ps[i]),'p') end
local E={f=false} E.__index=E setmetatable(E,{__index=P}) local e=setmetatable({},E) eq(pcall(callf,e),false)
eq(callf(ps[1]),'p') eq(('x'):upper(),'X')
print('lua-method ok')
