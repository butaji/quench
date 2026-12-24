-- The short paths of common operations and the edges where each must hand over to the long one.
local function show(t) local r = {} for i = 1, 6 do r[i] = tostring(t[i]) end return #t .. ':' .. table.concat(r, ',') end
local function nothing() end
local function two() return 1, 2 end
for round = 1, 3 do
  for i = 1, 3000 do local t = {i, nil, 3}; assert(t[3] == 3 and t[1] == i and t[2] == nil); t = {i, i + 1}; t[#t + 1] = 5; assert(#t == 3 and t[3] == 5) end
  print(show{1, 2, 3}, show{two()}, show{two(), 7}, show{(two())}, show{nothing()}, show{(nothing())}, rawlen{nil}, rawlen{nil, nil})
  local h = {1, nil, 3, nil, 5}; local n = 0; for k, v in pairs(h) do n = n + k * v end; print(n, h[5], next({nil, 4}))
  h[2] = 2; print(h[1], h[2], h[3], h[4], h[5]); local seen = {}; for k in pairs(h) do seen[#seen + 1] = k end; table.sort(seen); print(table.concat(seen, ' '))
  local g = {}; for i = 1, 100 do g[#g + 1] = i end; for i = 1, 50 do g[#g] = nil end; for i = 1, 5 do g[#g + 1] = -i end; print(#g, g[51], g[55], g[56])
  local d = {}; d[2] = 'b'; d[3] = 'c'; d.x = 1; d[1] = 'a'; print(#d, d[1], d[3]); d[#d + 1] = 'd'; print(#d, d[4])
end
-- length
local lt = setmetatable({1, 2}, {__len = function() return 42 end}); local plain = setmetatable({1, 2}, {}); local n = 0
for i = 1, 5000 do n = n + #lt + #plain + #'abc' end; print(n, pcall(function() return #5 end), pcall(function() local q; return #q end))
-- nil and friends
local x, y, z, f = nil, false, {}, 0; local c = 0
for i = 1, 5000 do if x == nil then c = c + 1 end if y == nil then c = c + 10 end if nil ~= z then c = c + 1 end if y == false then c = c + 1 end if f ~= nil then c = c + 1 end end; print(c)
local e = setmetatable({}, {__eq = function() return true end}); print(e == nil, e ~= nil, e == {}, {} == e, {} == {})
-- library functions with arguments given directly
for i = 1, 3000 do assert(math.floor(i + 0.5) == i and ('hello'):byte(2) == 101 and math.abs(-i) == i) end
print(math.floor(2^70), math.floor(-3.5), math.ceil(-3.5), math.floor('7.9'), math.floor(3), math.type(math.floor(3.0)), math.sqrt(16), math.sqrt('9'), math.abs(-2.5), math.deg(math.pi), math.rad(180), math.sin(0), math.exp(0))
for _, bad in ipairs{function() math.floor() end, function() math.floor({}) end, function() math.sqrt('x') end, function() ('a'):byte({}) end, function() setmetatable(1, {}) end, function() setmetatable({}) end, function() setmetatable({}, 1) end, function() setmetatable(setmetatable({}, {__metatable = 1}), {}) end, function() string.byte() end, function() math.abs() end} do print(pcall(bad)) end
print(('hello'):byte(), ('hello'):byte(1), ('hello'):byte(5), ('hello'):byte(6), ('hello'):byte(0), ('hello'):byte(-1), ('hello'):byte(1, 3)); print(select('#', ('hello'):byte(6)), select('#', ('hello'):byte(1, 0)), ('x'):byte(1.0))
print(getmetatable(setmetatable({}, nil)), setmetatable({}, {}) ~= nil)
-- for over ipairs, pairs and next
local p = setmetatable({}, {__index = function(_, k) if k < 4 then return k * 2 end end}); for i, v in ipairs(p) do io.write(i, '=', v, ' ') end; print()
local q = setmetatable({}, {__pairs = function() return function(_, k) k = (k or 0) + 1; if k < 4 then return k, -k end end, 0, nil end}); for k, v in pairs(q) do io.write(k, '=', v, ' ') end; print()
for k, v in next, {10, 20, 30} do io.write(k, '=', v, ' ') end; for k, v in next, {10, 20, 30}, 1 do io.write(k, '=', v, ' ') end; print()
local big = {}; for i = 1, 200 do big[i] = i; big['k' .. i] = i end; for r = 1, 50 do local s = 0; for k, v in pairs(big) do s = s + v; big[k] = nil end; assert(s == 40200); for i = 1, 200 do big[i] = i; big['k' .. i] = i end end; print('erased while walking')
for i, v in ipairs({1, 2, nil, 4}) do io.write(i, ' ') end; for i, v, extra in ipairs({5}) do print(i, v, extra) end
print(pcall(function() for i in ipairs() do end end)); print(pcall(function() for k in pairs(nil) do end end)); print(pcall(function() for k in next, 5 do end end)); print(pcall(function() for k in next, {}, 'gone' do end end))
print(pcall(function() for i, v in ipairs(5) do end end)); local cs = 0; for i, ch in ipairs(setmetatable({}, {__index = function(t, i) return i < 3 and i or nil end})) do cs = cs + ch end; print(cs)
local ip, st = ipairs({7, 8}); for i, v in ip, st, 0 do io.write(i, v, ' ') end; for i, v in ip, st, 1.0 do io.write(tostring(i), v, ' ') end; print()
-- kinds of value have methods
debug.setmetatable(true, {__index = {yes = function() return 'bool' end}}); print((true):yes(), (false):yes()); debug.setmetatable(true, nil)
debug.setmetatable(0, {__index = {inc = function(a) return a + 1 end}}); print((41):inc(), (1.5):inc()); debug.setmetatable(0, nil)
