require "tests.lib.rest" local s="abc"; assert(s:upper()=="ABC"); local mt=getmetatable("")
mt.__index=function(s,i) return i end; assert(s.foo=="foo"); mt.__index=string; assert(s:len()==3)
local A={} A.__index=A function A.f() return 1 end local o=setmetatable({},A)
local function call() return o:f() end
for i=1,5000 do assert(call()==1) end; A.f=function() return 2 end; assert(call()==2); A.f=nil
local B={f=function() return 3 end} setmetatable(A,{__index=B}); assert(call()==3); o.f=function() return 4 end; assert(call()==4); o.f=nil; assert(call()==3)
setmetatable(o,nil); assert(not pcall(call)); setmetatable(o,{__index=B}); assert(call()==3)
print"ok"
assert(("aB"):upper()=="AB" and string.len(12)==2 and string.upper(1.5)=="1.5")
assert(math.floor(2.5)==2 and math.floor(-2.5)==-3 and math.floor("7.9")==7 and math.floor(4)==4 and math.sqrt(16)==4.0 and math.sqrt("9")==3.0 and math.cos(0)==1.0)
for _,f in ipairs{function() return string.len() end, function() return string.len({}) end, function() return math.floor() end, function() return math.floor({}) end, function() return math.sqrt("x") end,
  function() return setmetatable(1,{}) end, function() return setmetatable({}) end, function() return setmetatable({},1) end, function() return setmetatable(setmetatable({},{__metatable=1}),{}) end} do
  assert(not pcall(f))
end
local t={}; assert(setmetatable(t,{__index=t})==t and setmetatable(t,nil)==t and getmetatable(t)==nil)
