local parent = {}
local item = setmetatable({next = nil}, {__index = parent})
if arg[1] then item.next = item end
if item.next then print("linked") else print("empty") end
