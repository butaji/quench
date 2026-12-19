-- awfy primitive: o:m(i): a method found through a metatable __index class table, one argument, one result
local N = tonumber(arg and arg[1]) or 1000
local C = {} function C:m (a) return a end
local o = setmetatable({}, {__index = C})
local x
for i = 1, N do
  x = o:m(i)
end
print(x)
