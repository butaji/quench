-- The table of globals: written in the main text, another one for a loaded text, and something that is no table.
do
local src=[[ local function p(o) return o.get() end  local n=0 for i=1,3000 do local o={get=function() return val end} n=n+(p(o) or 0) end return n ]]
print(load(src,"c","t",{val=7})())
print((pcall(load(src,"c","t",42))))
print(load(src,"c","t",setmetatable({},{__index=function() return 5 end}))())
local str=load([[ local o={g=function(self) return len end} local r for i=1,3000 do r=o:g() end return r==nil ]],"d","t","abc") print(pcall(str))
do local function g(o) return o.f(3) end local n=0 for i=1,5000 do local o={f=function(x) local _ENV={y=x} return y end} n=n+g(o) end print(n) end
local function late() return zz end local o={f=function() return zz end} local r=0 for i=1,9000 do if i==4500 then zz=3 end r=r+(o.f() or 0) end print(r)
end
do
local a=1 local function up() a=a+1 return a end
local real=_ENV
local function h() return tostring(up()) end
print(h(), up())
x=5
_ENV={print=print,x=9,real=real}
print(x, real.x, up(), pcall==nil)
y=3
local function g() y=y+1 return y,x end
for i=1,2000 do g() end
print(g()) print(real.y)
print((real.pcall(h)))
_ENV=real
print(x, h(), y)
print(load("_ENV={x=2,p=print} p(x) local function z() return x end return z()")())
print(load("local q=x _ENV={} return q,x","c","t",{x=8})())
end
