-- These integer keys share bucket zero for every capacity through 256.
local keys = {
  -1134, -1350, -1629, -1662, -2482, -2639, -2713, -2862, -2908,
  -3173, -3368, -3692, -4118, -4484, -4735, -4843, -4884, -4962,
  -5136, -5263, -5622, -6409, -6561, -6818, -7046, -7433, -7550,
  -7584, -8062, -8107, -8185, -8373, -9410, -9652, -9868, -10287,
  -10656, -11953, -12027, -12459, -12631, -12710, -12955, -13416, -13553,
  -13640, -14244, -14301, -14762, -14763, -15163, -15559, -15659, -15665,
}
local t = {}
for i = 1, 52 do t[keys[i]] = i end
for i = 1, 52, 3 do t[keys[i]] = nil end
for i = 1, #keys do
  if i > 52 or i % 3 == 1 then assert(t[keys[i]] == nil) else assert(t[keys[i]] == i) end
end
t[keys[52]], t[keys[53]] = 7, 8
assert(t[keys[52]] == 7 and t[keys[53]] == 8 and t[keys[54]] == nil)
print("dictionary misses ok")
