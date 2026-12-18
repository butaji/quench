-- towers primitive: self:m(a, b): a method found in the receiver's own fields, two arguments, no result
local N = tonumber(arg and arg[1]) or 1000
local o = {} function o:m(a, b) end
for i = 1, N do
  o:m(i, 2)
end
print(1)
