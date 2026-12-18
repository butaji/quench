local function two() return "p", "q" end
local a, b, c = two(), "z"
print(a, b, c)
local d, e = "only"
print(d, e)
local t = {}
t.x, t.y = two()
print(t.x, t.y)
local i = 1
local arr = {}
i, arr[i] = i + 1, "set"
print(i, arr[1], arr[2])
