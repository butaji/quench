-- table.sort: default order, a comparator, and an inconsistent comparator.
local function show(t) return table.concat(t, " ") end
local a = {5, 2, 9, 1, 5, 6, 3}
table.sort(a)
print(show(a))
local b = {"pear", "apple", "fig", "banana"}
table.sort(b, function(x, y) return x > y end)
print(show(b))
local c = {}
for i = 1, 40 do c[i] = (i * 17) % 23 end
table.sort(c)
print(show(c))
local d = {3, 1, 2}
table.sort(d, function(x, y) return true end)
print(#d)
print(pcall(table.sort, {1, "x", 2}))
print(pcall(table.sort, {3, 1, 2}, 7))
print(pcall(table.sort, nil))
print(show({}), show({7}))
