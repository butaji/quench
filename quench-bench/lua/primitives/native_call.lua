local N = tonumber(arg and arg[1]) or 0
local s, t = 0, {}
for i = 1, N do if rawequal(t, t) then s = s + 1 end end
print(s)
