-- Paired-walk control. Both loops read nodes 0,1,...,31 in order.
-- A stride of two splits that cycle into independent even and odd cycles.
local rounds = tonumber(arg[1])
local serial = arg[2] == 'serial'
local stride = serial and 1 or 2
local Element = {_CLASS = 'Element'}
-- Change the first key in pairs so both read sites see both shapes.
local mixed = arg[4] == 'mixed'
local nodes = {}
for i = 1, 32 do
    local v = i - 1
    local node = mixed and v % 4 >= 2 and {id = v, next = nil} or {val = v, next = nil}
    nodes[i] = setmetatable(node, {__index = Element})
end
for i = 1, 32 do nodes[i].next = nodes[(i - 1 + stride) % 32 + 1] end
-- Double the field count without changing the linked ring or the walk.
if arg[3] == 'wide' then
    for i = 1, 32 do
        nodes[i].pad1 = 0
        nodes[i].pad2 = 0
    end
end
local x, y = nodes[1], nodes[2]
if serial then
    for _ = 1, rounds do
        x = x.next
        x = x.next
    end
else
    for _ = 1, rounds do
        x = x.next
        y = y.next
    end
end
print((x.val or x.id) * 32 + (y.val or y.id))
