-- Carry the right operand around a loop, both with and without a later read.
local function walk(n, step, x, y, z)
    local saved = 0
    for i = 1, n do
        local old = y
        x = step + x
        y = step - y
        z = step ~ z
        saved = saved + old
    end
    return x, y, z, saved
end

for n = 0, 129 do
    local step = n - 63
    local x, y, z, saved = walk(n, step, 14, 7, 31)
    local odd = n % 2 == 1
    assert(x == 14 + step * n)
    assert(y == (odd and step - 7 or 7))
    assert(z == (odd and (step ~ 31) or 31))
    assert(saved == (n // 2) * step + (odd and 7 or 0))
end
