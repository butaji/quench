local t = {1, 2, nil, 4}
local c = 0
for i, v in ipairs(t) do c = c + 1 end
print(c)
local u = setmetatable({}, {__index = function(_, i) if i <= 3 then return i * i end end})
for i, v in ipairs(u) do io.write(i, ":", v, " ") end print()
