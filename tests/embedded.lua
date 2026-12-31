local function make(n)
  local t={key={n=n}}
  for i=1,n do t[i]={n=i} end
  return t
end
local w=tonumber(arg[1]) or 2
local a,b=make(w),make(w+1)
collectgarbage()
collectgarbage()
print(a.key.n+a[w].n+b.key.n+b[w+1].n)
