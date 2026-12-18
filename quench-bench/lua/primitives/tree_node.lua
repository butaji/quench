-- AWFY storage's node: a table with a named count, then its children appended by index.
local N = tonumber(arg and arg[1]) or 0
local total, leaf = 0, {n = 1}
for i = 1, N do
  local node = {n = 4}
  for j = 1, 4 do node[j] = leaf end
  total = total + #node
end
print(total)
