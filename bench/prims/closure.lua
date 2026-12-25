local n = tonumber(arg[1])
local function each(m, g) for i = 1, m do g(i) end end
local s = 0 for r = 1, n // 100 do each(100, function(i) s = s + i end) end print(s)
