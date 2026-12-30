-- Loops that fill a list up to different ends, and loops with two ways to go on. All printed as by Lua 5.4.
local function sum(t) local s="" for i=1,24 do s=s..(t[i]==nil and "." or t[i] and "T" or "f") end return s end
local function new() local t={} for i=1,24 do t[i]=i<0 end return t end
for turn=1,30 do local print = turn == 30 and print or function() end for m=0,20 do
  local t=new() for i=3,m do t[i]=true end print("for",m,sum(t))
  t=new() local k=3 while k<=m do t[k]=true k=k+1 end print("le",m,sum(t))
  t=new() k=3 while k<m do t[k]=true k=k+1 end print("lt",m,sum(t))
  t=new() k=3 repeat t[k]=true k=k+1 until k>m print("rep",m,sum(t))
  t=new() k=3 repeat t[k]=true if k>=m then break end k=k+1 until false print("brk",m,sum(t))
  t=new() k=3 repeat t[k]=true if k>m then break end k=k+1 until false print("brk2",m,sum(t))
  t=new() k=3 while k<=m do t[k]=true k=k+2 end print("two",m,sum(t))
  t=new() for i=m,3,-1 do t[i]=true end print("down",m,sum(t))
end end
local function by(b, m, k, some)
  while true do
    if k > 0 then b[1] = b[1] * m k = k - 1
    elseif k < 0 then some = some or b[1] % m ~= 0 b[1] = b[1] // m k = k + 1
    else return some end
  end
end
local z = #arg
for i = 1, 30 do
  local b = {7}
  local r, s = by(b, 10, 3 + z, false), b[1]
  local q = by(b, 10, -4 - z, false)
  if i == 30 then print(r, s, q, b[1]) end
end
