local names = {}
for i = 1, 64 do names[i] = 'field' .. i end
local function trial(n)
  local a, b, key = {}, {}, {}
  for i=1,n do a[names[i]]=i; b[names[i]]=2*i end
  for i=1,n,2 do a[names[i]]=-i end
  for i=2,n,2 do a[names[i]]=nil end
  for i=1,n do
    assert(b[names[i]]==2*i)
    if i%2==0 then assert(a[names[i]]==nil) else assert(a[names[i]]==-i) end
    a[names[i]]=i
  end
  a[key]=b
  assert(a[key]==b)
  for i=1,n do assert(a[names[i]]==i) end
end
for _, n in ipairs({0, 1, 2, 7, 16, 31, 32, 33, 64}) do trial(n) end
