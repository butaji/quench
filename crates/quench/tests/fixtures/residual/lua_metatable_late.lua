-- A table read before its metatable is set may miss through no chain: its class takes no prototype.
local C = {}
function C.m() return 1 end
local t = {}
local before = t.m
setmetatable(t, {__index = C})
return before
