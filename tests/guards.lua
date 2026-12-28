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
-- A last call takes no room, also behind an `if` and in a loop.
local even, odd
function even(n) if n == 0 then return true end return odd(n - 1) end
function odd(n) while n > 0 do return even(n - 1) end return false end
assert(even(3000000) and not even(3000001))
-- Without end, any other one is an error that can be caught, again and again. (Not on macOS yet.)
if not arg[1] then
    local function deep(n) return 1 + deep(n + 1) end
    for i = 1, 3 do local ok, e = pcall(deep, 1) assert(not ok and e == "stack overflow") end
end
print("guards ok")
