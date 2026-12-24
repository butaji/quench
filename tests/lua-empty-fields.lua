local text = {}
local function out(...) for i = 1, select("#", ...) do text[#text + 1] = (select(i, ...)) end end
local function print(...)
  local n = select("#", ...)
  for i = 1, n do text[#text + 1] = tostring((select(i, ...))) .. (i < n and "\t" or "") end
  text[#text + 1] = "\n"
end
local A={} A.__index=A A.kind="a"
local function mk(v) return setmetatable({x=v,y=nil},A) end
local a=mk(1) local b=mk(2) b.x=nil
local function rd(o) return o.x end
for i=1,5 do out(tostring(rd(a))," ",tostring(rd(b))," ") end print()
A.x="inherited"
print(rd(a),rd(b))
A.x=nil print(rd(b))
for i=1,4 do rd(b) end
A.x=9 print(rd(b)) A.x=nil
local function wr(o,v) o.x=v end
for i=1,5 do wr(a,i) wr(b,nil) end
A.__newindex=function(t,k,v) rawset(t,k,"via "..tostring(v)) end
wr(a,7) wr(b,8) print(a.x,b.x) wr(b,nil) wr(b,3) print(rd(b))
local P=setmetatable({x=1},{__index=function(t,k) return k.."!" end})
for i=1,4 do rd(P) end print(rd(P)) P.x=nil print(rd(P),rd(P))
local q={x=1} for i=1,4 do rd(q) end q.x=nil print(rd(q)) setmetatable(q,{__index={x="up"}}) print(rd(q),rd(q)) setmetatable(q,nil) print(rd(q))
local v=setmetatable({x=3},{__add=function(a,b) return a.x+b.x end}) print(v+v,rd(v)) v.x=nil print(rd(v)) getmetatable(v).__index=function() return "late" end print(rd(v),rd(v))
local r=setmetatable({},{__newindex=function(t,k,v) rawset(t,k,v*2) end}) wr(r,4) print(r.x) wr(r,5) print(r.x) r.x=nil wr(r,6) print(r.x)
gg=1 local function g() return gg end for i=1,4 do g() end print(g()) gg=nil print(g())
setmetatable(_G,{__index=function(t,k) return "G"..k end,__newindex=function(t,k,v) rawset(t,k,v+1) end})
print(g()) gg=5 print(g(),gg) local function sg(v) gg=v end sg(8) print(g()) sg(nil) print(g()) sg(1) print(g())
setmetatable(_G,nil) sg(nil) print(g()) for i=1,100 do _G["k"..i]=i end print(k7,g(),k100) sg(3) print(g())
local B=setmetatable({},{__index=A}) B.__index=B local c=setmetatable({x=1},B) for i=1,4 do rd(c) end c.x=nil print(rd(c)) A.x="far" print(rd(c)) A.x=nil B.x="near" print(rd(c)) print((pcall(rd,nil))) print((pcall(wr,5,1))) print(rd("s"))
local want = [[
1 nil 1 nil 1 nil 1 nil 1 nil 
1	inherited
nil
9
7	via 8
via 3
1
x!	x!
nil
up	up
nil
6	3
nil
late	late
8
5
12
1
nil
Ggg
6	6
8
Ggg
2
nil
7	nil	100
3
nil
far
near
false
false
nil
]]
assert(table.concat(text) == want, table.concat(text))
_G.print("ok")
