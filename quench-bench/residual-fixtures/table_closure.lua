local t = {}
t.read = function() return "shared" end
local v = t.read()
print(v)
