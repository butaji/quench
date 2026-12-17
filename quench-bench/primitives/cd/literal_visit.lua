local function consume(a, b) return a + b end
local function run(n)
    local frame = {7, n}
    return consume(frame[1], frame[2])
end
print(run(arg[1] and 19 or 17))
