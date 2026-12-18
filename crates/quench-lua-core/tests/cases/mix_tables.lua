local t = {10, 20, name = "box"}
t[3] = 30
t.count = #t
print(t[1] + t[2] + t[3], t.name, t.count)
local obj = {v = 3}
function obj:add(d) return self.v + d end
print(obj:add(4))
g = 5
print(g * 2)
local function two() return 1, 2 end
local x, y = two()
print(x, y)
