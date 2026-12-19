local t = {}
for i = 1, 3 do t[i / 1] = i end
print(#t, t[1], t[2], t[3])
local u = {[1] = "a", [2.0] = "b", [3] = "c"}
print(#u, u[2], u[2.0])
