local function E(e) return (tostring(e):gsub("^[^:]*:%d+: ", "")) end

local t = {"a", "b"}
table.insert(t, "c")
table.insert(t, 1, "z")
print(table.concat(t, ","), #t)
print(table.remove(t), table.remove(t, 1), table.concat(t, ","))
print(table.remove({}), #t)
print(E(select(2, pcall(table.insert, t, 9, "x"))))
print(E(select(2, pcall(table.insert, t))))
