-- A write to a hole of an array still asks __newindex; a write to an item does not.
local seen = {}
local t = setmetatable({1, 2, 3}, {__newindex = function(t, k, v) seen[#seen + 1] = k; rawset(t, k, v) end})
local function put(k, v) t[k] = v end
for round = 1, 100 do
  put(2, nil); put(2, 5); put(2, 6); put(1, round)
end
put(3, nil); put(3, 7); put(4, 8)
assert(#seen == 102 and seen[1] == 2 and seen[101] == 3 and seen[102] == 4)
assert(t[1] == 100 and t[2] == 6 and t[3] == 7 and t[4] == 8)
print("lua-newindex-hole: ok")
