-- A whole number too large for its word becomes an object while a field is written: a collection may fall just there. The argument moves when.
local pad, sink = {}, nil for i = 1, tonumber(arg[1]) do pad[i] = {i} end
local t = setmetatable({[1] = 1}, {__newindex = sink})
local function point(x, y) return {x = x, y = y} end
-- Only the first list is fully written with immediate values. Keep all three live across collections.
local full, gap, refs = {}, {}, {}
for i = 1, 129 do full[i] = true end
for i = 1, 129 do if i ~= 55 then gap[i] = true end end
for i = 1, 129 do refs[i] = true end
refs[55] = point(55, -55)
local points = {}
for i = 1, 3000 do
  local p, c = point(i, -i)
  p.x = p.x * 281474976710656 p.y = p.y - 0x7fffffffffffffff
  if i % 10 == 0 then points[#points + 1] = p end
end
for j = 1, #points do
  local p, i = points[j], j * 10
  if not (p.x == i << 48 and p.y == -i - 0x7fffffffffffffff) then print(i, p.x, p.y) error("bad") end
end
assert(full[55] and full[129] and gap[55] == nil and gap[129] and refs[55].y == -55)
local base = {w = 7} base.__index = base
local function c(v) return setmetatable({v = v}, base) end
local names, s = {"v", "w"}, 0 for i = 1, 4 do local t = c(i) t.v = t.v + 1 s = s + t[names[i % 2 + 1]] + t.w end assert(s == 50)
-- What was caught, or handed over between coroutines, stays an object when the next step makes one.
local co = coroutine.create(function() for i = 1, 3000 do coroutine.yield({i}) end end)
for i = 1, 3000 do local ok, t = coroutine.resume(co) assert(ok and t[1] == i) end
local function made(i) if i % 2 == 0 then error({i}) end return {i} end
for i = 1, 3000 do local ok, t = pcall(made, i) assert(ok == (i % 2 == 1) and t[1] == i) end
