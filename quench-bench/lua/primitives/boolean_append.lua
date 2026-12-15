local n = tonumber(arg and arg[1]) or 0
local flags = {}
for i = 1, n do flags[i] = true end
print(#flags)
