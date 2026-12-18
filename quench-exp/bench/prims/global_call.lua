-- towers primitive: assert(x, msg): a call of a global builtin
local N = tonumber(arg and arg[1]) or 1000
local x = true
for i = 1, N do
  assert(x, 'msg')
end
print(1)
