-- table.sort: a call on a small array (eight integers, reversed) through a local alias
local N = tonumber(arg and arg[1]) or 1000
local sort = table.sort
local x
for i = 1, N do
  local t = {8, 7, 6, 5, 4, 3, 2, 1}
  sort(t)
  x = t[1]
end
print(x)
