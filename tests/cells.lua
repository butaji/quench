-- What stood in a caught variable when a function was entered may be another thing behind a call.
local function run(a, b)
  local t, n, hot = a, 7, false
  local function change(i) if hot and i % 2 == 0 then t = b n = 9 end end
  local s = 0
  local function f(i)
    local r = t.x + n
    change(i)
    r = r * 10 + t.x + n
    return r
  end
  for i = 1, 20000 do s = (s + f(i)) % 100003 end
  print(s)
  hot = true
  for i = 1, 20000 do s = (s * 3 + f(i)) % 100003 if i % 5 == 0 then t = a n = 7 end end
  print(s)
end
run({x = 1}, {y = 5, x = 2})
-- A table that is caught stays the same one, but not what it is made of.
local kept, hot, s = {p = 1, z = 3}, false, 0
local function grow(i) if hot then kept[i % 3 == 0 and "u" or "v"] = i kept.p = nil kept.p = i end end
local function look(i) grow(i) return kept.p + kept.z end
for i = 1, 20000 do s = s + look(i) end
hot = true
for i = 1, 20000 do s = s + look(i) end
print(s)
-- It only grows, in a way that was never gone before.
do
  local kept, hot = {p = 1, z = 3}, false
  local function grow(i) if hot then kept.v = i end end
  local function look(i) grow(i) return kept.p + kept.z end
  for i = 1, 20000 do look(i) end
  hot = true
  print(look(1))
end
-- The function itself writes it, and goes on behind its own call.
local k, out = 3, 0
local function g(d)
  if d > 0 then
    k = (k * 5 + 1) % 17
    out = out + k
    g(d - 1)
    out = out + k * 3
  end
end
for i = 1, 3000 do g(i % 5) end
print(out)

-- A function in a list: what its call gives it, what it has caught, and what depends on the way.
do
  local n, more=#arg, #arg>1
  local function same(x) return x end
  local l={function(self) return n, #self end, function(self) return same("s") end, function() return more end}
  print(l[1](l), l[2](l), l[3](l))
  local a={name="a", f=function(s) return "f"..s.name end, g=function(s) return "g"..s.name end}
  local b={name="b"}
  local f=function(s) return "h"..s.name end
  if more then f=a.f end
  print(f(a))
  local k="f"
  for i=1,2 do f=a[k] print(f(a)) k="g" end
  f=a.f
  for i=1,2 do print(f(a)) f=a.g end
  local o=a
  f=o.f o=b print(f(o))
  -- several values from a call, given to one of two functions
  local function two(...) local x,y=... return y end
  f=two if more then f=same end
  print(f(table.unpack({n,"y"})))
  -- what a call gives is the last element
  local function past(x) return x>n end
  local z={[0]=past(0),past(1)}
  local bits={past(n),past(n),past(n),past(n),past(n),past(n),past(n),past(n+1)}
  print(z[0],z[1],bits[1],bits[8],bits[n+1])
end
