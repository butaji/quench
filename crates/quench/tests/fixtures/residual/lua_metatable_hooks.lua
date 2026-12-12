-- A metatable with a hook beside `__index` is no prototype link.
local t = setmetatable({}, {__eq = function() return true end})
return t
