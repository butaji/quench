local N = tonumber(arg and arg[1]) or 0
local t, s = {}, 0
for i = 1, N do t[(i * 7919) % 100003] = i end
for i = 1, N do s = (s + (t[(i * 7919) % 100003] or 0)) % 65536 end
print(s)
