local n=arg[1] and 6 or 10
local s={n=n}
local v={storage=s}
for i=1,13 do
  if v.storage.n<1000 then
    v.storage.n=2*v.storage.n
  end
end
print(v.storage.n)
