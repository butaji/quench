-- => 100000
local t = {f = 0}
for i = 1, arg[1] * 100000 do t.f = i end
print(t.f)
