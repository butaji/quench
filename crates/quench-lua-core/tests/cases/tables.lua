local t = {}
for i = 1, 5 do t[#t + 1] = i * i end
print(#t, t[5])
table.insert(t, 99)
table.insert(t, 1, 0)
print(#t, t[1], t[#t])
print(table.remove(t), table.remove(t, 1), #t)
print(table.concat({"a", "b", "c"}, ","))
local s = {5, 2, 8, 1}
table.sort(s)
print(table.concat(s, " "))
table.sort(s, function(a, b) return a > b end)
print(table.concat(s, " "))
local m = {[1.0] = "one", two = 2}
print(m[1], m.two, #m)
print(next({}))
print(select('#', table.unpack({1, 2, nil, 4}, 1, 4)))
