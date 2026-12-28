-- The comparison yields a plain truth word. The loop writes through __newindex.
local sink = {}
local t = setmetatable({[1] = 1}, {__newindex = sink})
t[1] = 22
assert(t[1] == 22 and sink[1] == nil)
t[1] = nil
for i = 1, 2 do
  t[i] = i
  assert(sink[i] == i and t[i] == nil)
end
