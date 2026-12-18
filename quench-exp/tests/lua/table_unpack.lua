-- table.unpack: default bounds, explicit bounds, holes, and the absent-table error.
local t = {1, 2, nil, 4}
print(table.unpack({1, 2, 3}))
print(table.unpack(t, 1, 4))
print(table.unpack({1, 2, 3}, 2))
print(table.unpack({1, 2, 3}, 2, 3))
print(select("#", table.unpack({}, 1, 0)))
print(select("#", table.unpack({}, 5, 3)))
print(unpack)
print(pcall(table.unpack))
print(pcall(table.unpack, nil, 1, 2))
