local n = tonumber(arg and arg[1]) or 1000
local sub, s = string.sub, "hello"
for i = 1, n do
  local c = sub(s, 2, 3)
end
