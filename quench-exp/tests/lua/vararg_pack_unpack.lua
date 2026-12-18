local t = table.pack(1, nil, 3, nil)
print(t.n, #{1, 2, 3}, table.unpack({1, 2, 3}, 2))
print(table.unpack({1, nil, 3}, 1, 3))
local function pass(...) return ... end
print(pass(1, 2), pass(), (pass(4, 5)))
print(select("#", pass(nil, nil)))
