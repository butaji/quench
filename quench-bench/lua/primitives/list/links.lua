-- Paired-walk control. Both loops read nodes 0,1,...,31 in order.
-- A stride of two splits that cycle into independent even and odd cycles.
local rounds = tonumber(arg[1])
local serial = arg[2] == 'serial'
local stride = serial and 1 or 2
local Element = {_CLASS = 'Element'}
local nodes = {}
for i = 1, 32 do
    nodes[i] = setmetatable({val = i - 1, next = nil}, {__index = Element})
end
for i = 1, 32 do nodes[i].next = nodes[(i - 1 + stride) % 32 + 1] end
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
print(x.val * 32 + y.val)
