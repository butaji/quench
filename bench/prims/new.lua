local n = tonumber(arg[1])
local o = {x = 0, y = 0} for i = 1, n do o = {x = i, y = o.x} end print(o.x, o.y)
