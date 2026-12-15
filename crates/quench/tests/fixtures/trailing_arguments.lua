local function none() end
local function one() return nil end
local function several(t) return nil, t, 4 end
local function many() return 1, 2, 3, 4, 5, 6, 7, 8, 9 end

local function count(...)
    return select("#", ...)
end

local function verify(t, a, b, c)
    if a ~= nil or b ~= t or c ~= 4 then error("argument order") end
    b.x = b.x + 1
    return t.x
end

local function forward(t)
    return verify(t, several(t))
end

local total = 0
local t = {x = 0}
for i = 1, 1000 do
    total = total + count(t, none()) + count(t, one()) + count(t, many())
    total = total + forward(t)
end
print(total, t.x)
