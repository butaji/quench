-- Regression coverage for Lua loop completion and control-flow exits.
local function expect(got, want, label)
    if got ~= want then
        error(label .. ": expected " .. tostring(want) .. ", got " .. tostring(got))
    end
end

local i = 0
while true do
    i = i + 1
    if i == 3 then break end
end
expect(i, 3, "while break")

local function returns_from_while()
    local n = 0
    while n < 8 do
        n = n + 1
        if n == 4 then return n end
    end
    return -1
end
expect(returns_from_while(), 4, "while return")

local closures = {}
i = 0
while i < 3 do
    i = i + 1
    local captured = i
    closures[i] = function() return captured end
end
expect(closures[1](), 1, "while closure 1")
expect(closures[2](), 2, "while closure 2")
expect(closures[3](), 3, "while closure 3")

local r = 0
repeat
    r = r + 1
until r == 4
expect(r, 4, "repeat completion")

local function returns_from_repeat()
    local n = 0
    repeat
        n = n + 1
        if n == 2 then return n end
    until n > 5
    return -1
end
expect(returns_from_repeat(), 2, "repeat return")

-- Check exits in both the polling chunk and the final chunk.
local function stride(limit, stop)
    local count = 0
    for index = 8193, limit, -2 do
        count = count + 1
        if index == stop then break end
    end
    return count
end
expect(stride(3), 4096, "exact chunk")
expect(stride(1), 4097, "final chunk")
expect(stride(1, 5), 4095, "break before poll")
expect(stride(-1, 1), 4097, "break after poll")

print("loop completion ok")
