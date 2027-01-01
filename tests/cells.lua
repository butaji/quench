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
