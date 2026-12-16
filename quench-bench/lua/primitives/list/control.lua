-- Exercise both exits of the List comparator at depths six and seven.
-- Each block has one shorter pair, one longer pair and two equal pairs.
local rounds, mode = tonumber(arg[1]), arg[2]
local methods = {}
local function shorter(self, x, y)
    while y do
        if not x then return true end
        x = x.next
        y = y.next
    end
    return false
end
methods.shorter = shorter
local function make(n)
    local head
    for i = 1, n do
        local node = {val = i, next = head}
        if mode ~= "plain" then
            setmetatable(node, {__index = methods})
        end
        head = node
    end
    return head
end
local a, b = make(6), make(7)
local total = 0
if mode == "method" then
    for i = 1, rounds do
        if methods:shorter(a, b) then total = total + 1 end
        if methods:shorter(b, a) then total = total + 2 end
        if methods:shorter(a, a) then total = total + 4 end
        if methods:shorter(b, b) then total = total + 8 end
    end
else
    assert(mode == "plain" or mode == "direct")
    for i = 1, rounds do
        if shorter(methods, a, b) then total = total + 1 end
        if shorter(methods, b, a) then total = total + 2 end
        if shorter(methods, a, a) then total = total + 4 end
        if shorter(methods, b, b) then total = total + 8 end
    end
end
print(total)
