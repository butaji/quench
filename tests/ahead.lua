-- What is done ahead ends in the way of a call that gets several values. The way not taken gives no value.
local function two(a) return a, 2 end
os.clock(two(1))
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

-- Each name prefers the first slot. The second write can grow the pair.
local a, b = {left=0}, {right=0}
local function pair(x)
  local t = {left=x, right=x+1}
  return t.left + t.right
end
for i=1,100 do assert(pair(i)==2*i+1) end
