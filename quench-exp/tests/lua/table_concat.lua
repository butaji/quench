-- table.concat: separator, range, numbers, and invalid elements.
local t = {"a", 1, 2.5, "z"}
print(table.concat(t))
print(table.concat(t, "-"))
print(table.concat(t, ", ", 2, 3))
print(table.concat(t, "", 3))
print(table.concat({}, "x"), table.concat({}, "x", 1, 0))
print(table.concat({1, 2, 3}, 0))
print(pcall(table.concat, {1, {}, 3}))
print(pcall(table.concat, {1, 2}, "", 1, 3))
print(pcall(table.concat, {true}))
print(pcall(table.concat, nil))
