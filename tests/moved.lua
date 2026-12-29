-- A whole number too large for its word becomes an object while a field is written: a collection may fall just there. The argument moves when.
local pad, sink = {}, nil for i = 1, tonumber(arg[1]) do pad[i] = {i} end
local t = setmetatable({[1] = 1}, {__newindex = sink})
local function point(x, y) return {x = x, y = y} end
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
local base = {w = 7} base.__index = base
local function c(v) return setmetatable({v = v}, base) end
local names, s = {"v", "w"}, 0 for i = 1, 4 do local t = c(i) t.v = t.v + 1 s = s + t[names[i % 2 + 1]] + t.w end assert(s == 50)
