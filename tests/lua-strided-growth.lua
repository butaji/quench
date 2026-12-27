-- Strides and endpoints come from callers. Cross the allocated prefix and grow it.
local function stepped(t, start, step, stop)
    local k = start
    while k <= stop do
        t[k - 1] = false
        k = k + step
    end
end

local function check(n)
    for step = 1, 31 do
        local t = {}
        for j = 1, n do t[j] = true end
        local first = 2 * step
        stepped(t, first, step, n + 4)
        for j = 1, n + 3 do
            if j + 1 >= first and (j + 1) % step == 0 then
                assert(t[j] == false)
            elseif j <= n then
                assert(t[j] == true)
            else
                assert(t[j] == nil)
            end
        end
    end
end

for n = 0, 16 do check(n) end
for n = 4095, 4097 do check(n) end

-- A zero or negative key lives outside the dense prefix, even when it is empty.
for n = 0, 8 do
    local t = {}
    for j = 1, n do t[j] = true end
    stepped(t, -2, 1, n + 2)
    for j = -3, n + 1 do assert(t[j] == false) end
    assert(t[-4] == nil and t[n + 2] == nil and #t == n + 1)
end
