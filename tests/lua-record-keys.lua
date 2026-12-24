local function point(x, y) return {x = x, y = y, name = "p"} end
local sum = 0
for i = 1, 100 do local p = point(i, 2 * i) sum = sum + p.x + p.y end
local q = {left = {key = 1}, right = {key = 2}}
assert(sum == 15150, "a record literal keeps its fields")
assert(q.left.key + q.right.key == 3, "nested record literals keep their fields")
local seen = 0
for k, v in pairs(point(1, 2)) do seen = seen + 1 end
assert(seen == 3, "a record literal's names are there at run time")
print("ok")
