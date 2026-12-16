local N = tonumber(arg and arg[1]) or 0
local C = {} C.__index = C
local s = 0
for i = 1, N do local o = setmetatable({a = i, b = nil}, C); o.b = i; o.c = s; s = (s + o.b + o.c) % 65536 end
print(s)
