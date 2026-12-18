local Base = {greet = function() return "base" end, kind = "b"}
Base.__index = Base
local Mid = setmetatable({kind = "m"}, Base)
Mid.__index = Mid
local obj = setmetatable({}, Mid)
print(obj.greet(), obj.kind, rawget(obj, "kind"), obj.missing)
