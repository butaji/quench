-- towers primitive: o.next = v: a write to an existing field
local N = tonumber(arg and arg[1]) or 1000
local o = {size = 1, next = false}
for i = 1, N do
  o.next = i
end
print(o.next)
