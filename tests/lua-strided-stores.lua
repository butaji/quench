-- Exercise short tails, four stores at the bound, and chunk transitions.
local function mark(t, n)
    local count = 0
    for i = 2, n do
        if t[i - 1] then
            count = count + 1
            local k = i + i
            while k <= n do
                t[k - 1] = false
                k = k + i
            end
        end
    end
    return count
end

local function check(n)
    local t, expected = {}, 0
    for i = 1, n do t[i] = true end
    local actual = mark(t, n)
    for i = 2, n do
        local d = 2
        while d * d <= i and i % d ~= 0 do d = d + 1 end
        local prime = d * d > i
        assert(t[i - 1] == prime)
        if prime then expected = expected + 1 end
    end
    assert(actual == expected and #t == n and (n == 0 or t[n]))
end

for n = 0, 24 do check(n) end
for n = 4095, 4098 do check(n) end
check(8193)

-- A short array must still consult __index for every absent flag, in order.
for _, n in ipairs({5, 6, 7, 8, 9, 4096, 4097, 4098, 8194}) do
    local t, seen = {}, 0
    for i = 1, n - 4 do t[i] = false end
    setmetatable(t, {__index = function(_, i)
        seen = seen + 1
        assert(i == n - 4 + seen)
        return false
    end})
    assert(mark(t, n) == 0 and seen == 3)
end

-- Only the constant is shared across turns. The destination swaps every turn.
local function alternate(a, b, n)
    local k = 1
    while k <= n do
        a[k] = false
        a[k + 1] = true
        a[k + 2] = false
        a[k + 3] = k
        a, b = b, a
        k = k + 4
    end
end

for _, n in ipairs({0, 4, 8, 12, 4096}) do
    local a, b = {}, {}
    for j = 1, n do a[j], b[j] = j, j end
    alternate(a, b, n)
    for k = 1, n, 4 do
        local changed, other = a, b
        if k % 8 == 5 then changed, other = b, a end
        assert(changed[k] == false and changed[k + 1] == true)
        assert(changed[k + 2] == false and changed[k + 3] == k)
        for j = k, k + 3 do assert(other[j] == j) end
    end
end

-- A false run may end on a truthy zero or on a reference to the table itself.
for _, n in ipairs({8, 9, 17, 63, 4095, 4096, 4097, 8193}) do
    local t, expected = {}, {}
    for i = 1, n do
        local flag = false
        if i % 7 == 3 then flag = 0 end
        if i % 11 == 6 then flag = t end
        t[i], expected[i] = flag, flag
    end
    local count = 0
    for i = 2, n do
        if expected[i - 1] then
            count = count + 1
            for k = 2 * i, n, i do expected[k - 1] = false end
        end
    end
    assert(mark(t, n) == count)
    for i = 1, n do assert(t[i] == expected[i]) end
end
