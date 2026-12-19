-- awfy primitive: setmetatable({v = i}, {__index = C}): a two-table object allocation (fields plus a fresh metatable)
local N = tonumber(arg and arg[1]) or 1000
local C = {}
local x
for i = 1, N do
  x = setmetatable({v = i}, {__index = C})
end
print(x.v)
