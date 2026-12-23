local s="abc"; assert(s:upper()=="ABC"); local mt=getmetatable("")
debug.setmetatable(1,{__index={half=function(x) return x/2 end}}); assert((8):half()==4 and (3.5):half()==1.75)
debug.setmetatable(nil,{__index=function() return 7 end}); local n; assert(n.x==7); debug.setmetatable(nil,nil)
assert(not pcall(function() return n.x end))
debug.setmetatable(true,{__call=function(a,b) return b end}); assert((true)(5)==5); debug.setmetatable(true,nil)
debug.setmetatable(print,{__index={z=1}}); assert(print.z==1); debug.setmetatable(print,nil)
mt.__index=function(s,i) return i end; assert(s.foo=="foo"); mt.__index=string; assert(s:len()==3)
local A={} A.__index=A function A.f() return 1 end local o=setmetatable({},A)
local function call() return o:f() end
for i=1,5000 do assert(call()==1) end; A.f=function() return 2 end; assert(call()==2); A.f=nil
local B={f=function() return 3 end} setmetatable(A,{__index=B}); assert(call()==3); o.f=function() return 4 end; assert(call()==4); o.f=nil; assert(call()==3)
setmetatable(o,nil); assert(not pcall(call)); setmetatable(o,{__index=B}); assert(call()==3)
print"ok"
