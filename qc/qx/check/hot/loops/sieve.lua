local function round(K)
  local f = {}
  for i = 1, K do f[i] = true end
  local c = 0
  for i = 2, K do if f[i] then c = c + 1 for j = i + i, K, i do f[j] = false end end end
  return c
end
local r = 0
for q = 1, 200000 do r = round(4000) end
print(r == 550 and "ok" or r)
