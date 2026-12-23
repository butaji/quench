local function f(a)
 local s=0
 for i=0,a do
  s=(s+i*3)%1000
 end
 return s
end
print(f(30000))
