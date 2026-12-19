local n = tonumber(arg and arg[1]) or 1000
local select = select
for i = 1, n do
  local c = select(2, i, i)
end
