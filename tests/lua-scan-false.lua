local function count(a,n)
  local c = 0
  for i=2,n do
    if a[i-1] then c=c+1 end
  end
  return c
end
for n=2,41 do
  local a = {}
  for i=1,n do a[i]=false end
  for i=1,n-1,3 do a[i]=0 end
  assert(count(a,n)==(n+1)//3)
end
print('ok')
