local base = {greet = function(self) return "hi " .. self.name end}
local obj = setmetatable({name = "lua"}, {__index = base})
print(obj:greet(), obj.missing)
local proxy = setmetatable({}, {__newindex = function(t, k, v) rawset(t, k, v * 2) end})
proxy.a = 5
print(proxy.a)
local named = setmetatable({}, {__tostring = function() return "NAMED" end})
print(tostring(named))
print(getmetatable(obj) ~= nil, rawget(obj, "greet"))
