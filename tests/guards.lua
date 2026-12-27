-- Warm a function on one tag, then cross its guards repeatedly.
local function f(x)
    if type(x) == "number" then return x + 1 end
    if type(x) == "string" then return #x end
    return x and 1 or 0
end
for i = 1, 20 do assert(f(i) == i + 1) end
for i = 1, 20 do assert(f("abc") == 3) end
for i = 1, 20 do
    assert(f(false) == 0)
    assert(f(true) == 1)
    assert(f(i) == i + 1)
end
print("guards ok")
