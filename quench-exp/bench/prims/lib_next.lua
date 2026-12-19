local n = tonumber(arg and arg[1]) or 1000
local next, t = next, {1}
for i = 1, n do
  local k = next(t)
end
