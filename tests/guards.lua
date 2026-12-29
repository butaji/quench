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
-- Five values that may be of any kind go round in two loops: more than the inner one had room for when it began.
local function round(a, b, c, d, e)
    for i = 1, 120 do
        for j = 1.0, 6 do
            e = e + j
            e = a
            a = b
            if b > 1e6 or b < -1e6 then b = 0.5 end
            if c > 1e6 or c < -1e6 then c = 2 end
            if d > 1e6 or d < -1e6 then d = 0 end
            if e > 1e6 or e < -1e6 then e = 1 end
        end
    end
    return a, b, c, d, e
end
for i = 1, 12 do local a, b, c, d, e = round(1, -1, -1, 0.0, 1) assert(a == -1 and b == -1 and c == -1 and d == 0 and e == -1) end
for i = 1, 12 do local a, b, c, d, e = round(7, 0, 2, 0.0, 0) assert(a == 0 and b == 0 and c == 2 and d == 0 and e == 0) end
print("guards ok")
