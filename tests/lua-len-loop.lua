-- The length of a table as the end of a loop, and lengths of texts and of tables with __len beside it
local bodies = {}
for i = 1, 5 do bodies[i] = { x = i * 0.5 } end
local function sum(t) local s = 0.0; for i = 1, #t do local b = t[i]; b.x = b.x + 0.25; s = s + b.x end; return s end
local s = 0.0
for _ = 1, 20000 do s = s + sum(bodies) end
assert(s == 250162500.0, s)
local function len(v) return #v end
local n = 0
local m = setmetatable({}, { __len = function() return 7 end })
for i = 1, 20000 do n = n + len("abc") + len(bodies) + len("") + len(m) end
assert(n == 20000 * (3 + 5 + 0 + 7), n)
assert(not pcall(len, 1))
print("lua len loop ok")
