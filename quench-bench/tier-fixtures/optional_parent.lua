local parent = {}
local item = setmetatable({}, {__index = parent})
if arg[1] then item.next = 0 end
if item.next then print("linked") else print("empty") end
