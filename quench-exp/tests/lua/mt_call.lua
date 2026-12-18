local callable = setmetatable({}, {__call = function(self, a, b) return a + b, self end})
local s, me = callable(3, 4)
print(s, me == callable)
print(select("#", callable(1, 1)))
