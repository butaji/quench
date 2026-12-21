-- => 300000
local t = {f = 3}
local s = 0
for i = 1, arg[1] * 100000 do s = s + t.f end
print(s)
