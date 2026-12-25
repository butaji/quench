local n = tonumber(arg[1])
local o = {x = 0, y = 1, z = 2} for i = 1, n do o.x = o.x + o.y end print(o.x)
