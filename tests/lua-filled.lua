-- an object that one arm only fills and the other gives away is still made in both
local function filled(n) local a = {}; for i = 1, n do a[i] = true end; return a end
local s = 0
for k = 1, 400000 do s = s + #filled(100) end
print(s)
local function kept(n) local a = {}; for i = 1, n do if i % 2 == 0 then a.x = i else a[i] = i end end; if n > 5 then return a end; return nil end
s = 0
for k = 1, 30000 do local a = kept(k % 11); if a then s = s + a.x + a[1] end end
print(s)
