local function f() return 1, 2, 3 end
print(f())
print(f(), 10)
print((f()))
local t = {f(), f()}
print(#t, t[1], t[2], t[4])
local a, b, c, d = f()
print(a, b, c, d)
local x, y = (f())
print(x, y)
