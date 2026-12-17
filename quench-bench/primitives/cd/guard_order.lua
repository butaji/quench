local function alloc(n) return {n = n} end

local function grow(v)
    if v.storage.n < v.last then return alloc(2 * v.storage.n).n end
    return 24
end

local n = arg[1] and 13 or 1073741824
print(grow({last = 14, storage = {n = n}}))
