local store = {}
local p = setmetatable({}, {__newindex = store})
p.a = 1
print(rawget(p, "a"), store.a)
local seen = {}
local q = setmetatable({}, {__newindex = function(t, k, v) seen[#seen + 1] = k; rawset(t, k, v * 2) end})
q.x = 5; q.x = 7
print(q.x, #seen, seen[1])
