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
