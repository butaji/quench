-- Tables that send each other on for what they lack. All printed as by Lua 5.4.
local function try(f, ...) local ok, e = pcall(f, ...) print(ok, (tostring(e):gsub("^[^:]*:%d+: ", ""))) end
local a = {} setmetatable(a, {__index = a})
try(function() return a[1] end)
local b, c = {}, {} setmetatable(b, {__index = c}) setmetatable(c, {__index = b})
try(function() return b[7] end)
local d = {} setmetatable(d, {__newindex = d})
try(function() d.x = 1 end)
try(function() d[1] = 1 end)
local e, f = {}, {} setmetatable(e, {__newindex = f}) setmetatable(f, {__newindex = e})
try(function() e.x = 1 end)
local t = {} for i = 1, 1500 do t = setmetatable({}, {__index = t, __newindex = t}) end
try(function() return t.x end)
try(function() t.x = 5 return t.x end)
