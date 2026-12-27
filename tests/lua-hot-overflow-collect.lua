require "tests.lib.rest" -- A collection at each of the last levels before a stack overflow: the collector must not overflow half way.
local deep, last = 0, nil
local function f(n) deep = n if last and n > last and n < last + 100 then collectgarbage() end return f(n + 1) + 1 end
-- Once f is compiled, more levels fit: how many is known when two runs in a row reach the same one.
local before
repeat before = deep pcall(f, 0) until deep == before
for i = 1, 3 do
  -- The code may be made only now: then the next round knows how many levels fit.
  last = deep - 60
  local ok, e = pcall(f, 0)
  assert(not ok and tostring(e):find("stack overflow"))
end
local keep = {}
for j = 1, 100000 do keep[j] = { j, "x" .. j } end
for j = 1, 100000 do assert(keep[j][1] == j and keep[j][2] == "x" .. j) end
print("overflow while collecting ok")
