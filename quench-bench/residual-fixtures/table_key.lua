local t = {}
t.a = "one"
t.b = "two"
local function read(k) return t[k] end
local a = read("a")
print(a)
