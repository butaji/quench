-- A warmed read can skip the activation. It still returns exactly one value.
local function visit(x, previous)
    local function read() return x end
    for i = 1, 40 do
        local value = read()
        previous()
    end
    return 1, read()
end
local function empty() end
local function many() return 8, 9, 10 end
print(visit(42, empty))
print(visit(43, many))
