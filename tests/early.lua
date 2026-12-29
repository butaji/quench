local t, s = {}, 0
for i = 1, 5 do t[i] = i * i s = s + i end
local n, u = 0
while n < 7 do n = n + 2 if n > 4 then u = n end end
for i = 1, 3 do for j = 1, 3 do if j == 2 then break end s = s + j end end
print("go", s, 1.5)
local fs = {}
for i = 1, 3 do fs[i] = function() i = i + 1 return i end end
print(fs[1](), fs[1](), fs[2](), t[5], n, u)
-- A list that gets too long, and more objects of a kind than facts can tell apart.
local long = {}
for i = 1, 17000 do long[i] = i end
local all, sum = {}, 0
for i = 1, 25 do all[i] = {k = i} end
for i = 1, #all do sum = sum + all[i].k end
print(#long, long[9], sum)
-- Two conditions that end on the same row, behind which registers are given back.
local function never() local best for i = 1, #arg do if 0.0 then if best then best = s end end end return best end
print(never())
for i = 1, #arg do s = s + 37 print(arg[i], s, 3) end
