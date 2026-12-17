local function walk(x, y)
    while y ~= 0 do
        if x == 0 then return true end
        x = x - 1
        y = y - 1
    end
    return false
end

print(walk(300000, 300001), walk(300001, 300000))
print(walk(-0.0, 1), walk(0, -0.0), walk(0/0, 1))
print(walk(false, 0), walk(0, false), walk(0, "0"), walk(0, {}))
