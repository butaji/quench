local text = {}
local function out(...) for i = 1, select("#", ...) do text[#text + 1] = (select(i, ...)) end end
local function print(...)
  local n = select("#", ...)
  for i = 1, n do text[#text + 1] = tostring((select(i, ...))) .. (i < n and "\t" or "") end
  text[#text + 1] = "\n"
end
local function two() return 1,2 end local function none() end local function one() return 7 end
print(two()) print((two())) print(two(),two()) print(none()) print((none())) print(one(),none()) print(select("#",none()),select("#",one()),select("#",two()))
local function t2() return two() end local function tn() return none() end print(t2()) print((t2())) print(select("#",tn())) local x=t2() print(x,select("#",one()))
local a,b,c=two() print(a,b,c) local t={two(),two()} print(#t) t={two(),(two())} print(#t)
local function va(...) return ... end print(va(1,nil,nil)) print(select("#",va(1,nil,nil)),(va(4,5))) print(select("#",va()))
print(pcall(two)) print(pcall(error,"x")) print(select("#",pcall(none)))
local co=coroutine.wrap(function(...) local a,b=coroutine.yield(two()) print(a,b) return two() end) print(co(1)) print(co(8,9))
local mt={__index=function(t,k) return k,2 end,__call=function(self,a) return a,self and 1 end,__add=function() return 5,6 end,__eq=function() return true,1 end,__lt=function() return nil,1 end,__len=function() return 9,9 end}
local o=setmetatable({},mt) print(o.foo) print(o(3)) print((o(3))) print(o+o) print(o<o) print(#o) print(o==setmetatable({},mt))
local function cl() local z<close> = setmetatable({},{__close=function() return 3,4,5 end}) return two() end print(cl()) print((cl())) print(select("#",cl()))
local function cl2() local z<close> = setmetatable({},{__close=function() local a,b=two() return a end}) return 5,6,7 end print(cl2()) print(cl2(),1)
for i,v in (function() return ipairs{4,5} end)() do out(i,v," ") end print()
for k,v in next,{q=1} do print(k,v) end
local f=function() return two() end table.sort({3,2,1},function(a,b) f() return a<b end) print(one()) print(select("#",one()))
print(("abc"):byte(1,-1)) print(("abc"):byte()) print(("abc"):byte(10)) print(select("#",("abc"):byte(10))) print(string.find("abc","b")) print((string.find("abc","b")))
print(assert(1,2,3)) print((assert(1,2))) print(string.gsub("aaa","a",function(x) return "b","c" end)) print(tostring(setmetatable({},{__tostring=function() return "T",1 end})))
print(load("return 1,2,3")()) print((load("return 1,2,3")())) print(select("#",load("")()))
for i=1,3000 do local p=two() local q,r=t2() if i==3000 then print(p,q,r,select("#",none()),select("#",t2())) end end
local function rec(n) if n==0 then return 1,2,3 end return rec(n-1) end print(rec(5000)) print((rec(50)))
local want = [[
1	2
1
1	1	2

nil
7
0	1	2
1	2
1
0
1	1
1	2	nil
3
2
1	nil	nil
3	4
0
true	1	2
false	x
1
1	2
8	9
1	2
foo
3	1
3
5
false
9
true
1	2
1
2
5	6	7
5	1
14 25 
q	1
7
1
97	98	99
97

0
2	2
2
1	2	3
1
bbb	3
T
1	2	3
1
0
1	1	2	0	2
1	2	3
1
]]
assert(table.concat(text) == want, table.concat(text))
_G.print("ok")
