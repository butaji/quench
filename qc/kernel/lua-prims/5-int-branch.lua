-- => 50000
local c = 0
for i = 1, arg[1] * 100000 do
  if i < 50001 then c = c + 0 else c = c + 1 end
end
print(c)
