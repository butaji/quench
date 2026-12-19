print(table.concat({1, 2.5, "x"}, "-"), table.concat({}, ","), table.concat({"a", "b", "c"}, ", ", 2, 3))
local t = {5, 2, 9, 1, 7}
table.sort(t)
print(table.concat(t, " "))
table.sort(t, function(a, b) return a > b end)
print(table.concat(t, " "))
local words = {"pear", "Apple", "fig"}
table.sort(words)
print(table.concat(words, " "))
