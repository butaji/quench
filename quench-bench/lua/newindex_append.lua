-- Indexed appends into tables with a named field: a site that learned a hook-free shape must
-- still call __newindex on tables of other shapes (metatable attached before or after, hook
-- that itself stores by index), and value keys beside the array part stay one key each.
local log = {}
local mt = {__newindex = function(t, k, v) log[#log + 1] = k; rawset(t, k, v) end}
local function fill(t) for i = 1, 4 do t[i] = i * 10 end return t end
for r = 1, 3 do
  local a = fill({n = 4})
  local b = fill(setmetatable({n = 4}, mt))
  local c = {n = 4}; setmetatable(c, mt); fill(c)
  local d = {n = 4}; d[3] = 7; fill(d)
  local e = {n = 4, [6] = 60}; fill(e); e[5] = 50
  print(r, #log, a[4], b[4], c[4], #d, d[3], e[5], e[6], #e)
  local s = 0; for k, v in pairs(e) do s = s + (type(k) == 'number' and v or 0) end
  print('sum', s)
end
local nm = setmetatable({}, {__index = function() return 'x' end})
local t = {n = 1}
for i = 1, 3 do t[i] = nm end
print(#t, t[3][9])
