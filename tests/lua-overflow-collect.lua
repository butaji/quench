-- A collection at each of the last levels before a stack overflow: the collector must not overflow half way.
local deep, last = 0, nil
local function f(n) deep = n if last and n > last then collectgarbage() end return f(n + 1) + 1 end
-- Compiled code goes deeper than the first run, so the depth is taken once it stays the same.
local was
repeat was = deep pcall(f, 0) until deep == was
last = deep - 60
for i = 1, 3 do
  local ok, e = pcall(f, 0)
  assert(not ok and tostring(e):find("stack overflow"))
end
local keep = {}
for j = 1, 100000 do keep[j] = { j, "x" .. j } end
for j = 1, 100000 do assert(keep[j][1] == j and keep[j][2] == "x" .. j) end
print("overflow while collecting ok")
