local function f(...) return select('#', ...), select(2, ...) end
print(f(1, nil, 3))
print(select(-1, "a", "b", "c"), select(-2, "a", "b", "c"))
print(pcall(select, 0, 1))
print(select('#'), select('#', nil, nil))
