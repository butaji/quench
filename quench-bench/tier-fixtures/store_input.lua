local function alloc(n)
    local t = {}
    t.n = n
    return t
end
local function grow(idx)
    local storage = alloc((math.max(idx, 10)))
    return storage.n
end
print(grow(42))
