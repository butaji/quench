-- The hot loops the push check counts: instructions a round of the compiled code, once nothing is compiled any more.
local function round(K) local s = 0 for i = 1, K do s = s + i end return s end
local r = 0
for q = 1, 1000000 do r = round(10000) end
print(r == 50005000 and "ok" or r)
