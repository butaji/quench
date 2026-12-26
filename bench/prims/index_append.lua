-- Growing a dense array exercises both spare capacity and backing-store growth.
local n = tonumber(arg and arg[1]) or 1000
local t = {}
for i = 1, n do t[i] = i end
assert(#t == n and t[1] == 1 and t[n] == n)
print(t[n])
