-- table.insert: the append form and the positional form, with the argument errors.
local function msg(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end
local t = {}
table.insert(t, "a")
table.insert(t, "b")
table.insert(t, 1, "first")
table.insert(t, 3, "mid")
table.insert(t, #t + 1, "end")
print(table.concat(t, ","), #t)
print(pcall(table.insert, t, 0, "x"))
print(pcall(table.insert, t, 99, "x"))
print(pcall(table.insert, t, 1, 2, 3))
print(pcall(table.insert, t))
print(pcall(table.insert, nil, 1))
print(pcall(table.insert, {}, "x", "y"))
local e = {}
table.insert(e, 1, "only")
print(e[1], #e)
