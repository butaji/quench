require "tests.lib.rest" -- Arrays with holes, removals while walking, shrinking ends and metatables, before and after the code is compiled.
local said = {}
local function print(...) local p = table.pack(...) for i = 1, p.n do p[i] = tostring(p[i]) end said[#said + 1] = table.concat(p, '\t') .. '\n' end
local function dump(t) local s={} for k,v in pairs(t) do s[#s+1]=tostring(k)..'='..tostring(v) end table.sort(s) return table.concat(s,',') end
local t={} for i=1,20 do t[i]=i end
for k in pairs(t) do t[k]=nil end print(dump(t), next(t))
for i=1,10 do t[i]=i end t[10]=nil t[9]=nil print(#t, t[9], t[10], t[11]); t[9]=false print(#t,t[9],t[10])
t[5]=nil t[5]=55 print(t[5],#t, dump(t))
local u={1,2,3,nil,5,nil} print(u[5], u[4], u[6], u[7]) u[4]=4 print(u[4],#u) u[6]=6 u[7]=7 print(#u, dump(u))
local q={} for i=1,100 do q[#q+1]=i end local s=0 while #q>0 do s=s+table.remove(q,1) if #q%7==3 and s<4000 then q[#q+1]=1 end end print(s,#q,q[1],next(q))
local a={} for i=1,50 do a[i]=i end for i=50,20,-1 do a[i]=nil end for i=1,60 do said[#said+1]=tostring(a[i])..' ' end print(#a)
a[25]=1 print(a[25],#a, a[20], a[24]) for i=20,30 do a[i]=i end print(#a, a[25],a[30],a[31])
local sw=function(v,i,j) local x=v[i] v[i]=v[j] v[j]=x end
for r=1,200000 do sw(a,1+r%30,1+(r*7)%30) end local z=0 for i=1,#a do z=z+a[i] end print(z)
for r=1,100000 do local h={} h[1]=r h[2]=nil h[3]=3 if h[2]~=nil or h[3]~=3 or h[4]~=nil or h[0]~=nil or h[-1]~=nil then error'x' end end
local m=setmetatable({1,2},{__index=function(_,k) return k*10 end,__newindex=function(t,k,v) rawset(t,k,v+1) end})
for r=1,50000 do if m[1]~=1 or m[3]~=30 then error'm' end end m[3]=3 print(m[3], m[4]) m[1]=nil print(m[1]) m[1]=7 print(m[1])
local want = [[
	nil
8	nil	nil	nil
9	false	nil
55	9	1=1,2=2,3=3,4=4,5=55,6=6,7=7,8=8,9=false
5	nil	nil	nil
4	5
7	1=1,2=2,3=3,4=4,5=5,6=6,7=7
5133	0	nil	nil
1 2 3 4 5 6 7 8 9 10 11 12 13 14 15 16 17 18 19 nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil nil 19
1	19	nil	nil
30	25	30	nil
465
4	40
10
8
]]
assert(table.concat(said) == want, table.concat(said))
