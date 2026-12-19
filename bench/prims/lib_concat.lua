local n = tonumber(arg and arg[1]) or 1000
local concat, t = table.concat, {"a","b"}
for i = 1, n do
  local s = concat(t, ",")
end
