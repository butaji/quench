local n = tonumber(arg[1])
local o = {x = 0.0, y = 1.5} for i = 1, n do o.x = o.x + o.y * 0.5 end print(o.x)
