-- a.k = a.k - x * b.l * y and the like, done as one step: also where a read, a sum or the write is not the usual one.
local log = {}
local number = setmetatable({}, {__mul = function(a, b) log[#log + 1] = '*'; return 2 end, __add = function(a, b) log[#log + 1] = '+'; return 3 end,
  __sub = function(a, b) log[#log + 1] = '-'; return 4 end, __div = function(a, b) log[#log + 1] = '/'; return 5 end})
local function less(a, b, x, y) a.k = a.k - x * b.l * y; return a.k end
local function more(a, b, x, y) a.k = a.k + x * b.l * y; return a.k end
local function sum(a, b, x) a.k = a.k + x * b.l; return a.k end
local function add(a, x) a.k = a.k + x; return a.k end
local function sub(a, x) a.k = a.k - x; return a.k end
-- the old value is read again behind the step
local function both(a, b, x) local was = a.k; a.k = was + x * b.l; return was, a.k end
local function say(...) local t = {} for i = 1, select('#', ...) do local v = select(i, ...); t[i] = type(v) == 'table' and 'table' or tostring(v) end print(table.concat(t, ' ')) end
-- sums of products: what is no fraction may stand anywhere in them
local function sums(a, b, c, d) local p = a * b + c local q = (a - b) / c * d local r = a + b - c * d local s = d - a * b * c return p, q, r, s, p - q + r end
local function shown(v) return v ~= v and 'nan' or type(v) == 'table' and 'table' or math.type(v) == 'float' and string.format('%.10g f', v) or v end
for round = 1, 3 do
  for _, a in ipairs{1.5, 2, '3', number, 0 / 0} do
    for _, b in ipairs{0.5, -4, '5', number} do
      for _, c in ipairs{0.25, 3, number} do
        for _, d in ipairs{1.25, 7} do
          log = {}
          local p, q, r, s, t = sums(a, b, c, d)
          say(shown(p), shown(q), shown(r), shown(s), shown(t), table.concat(log))
        end
      end
    end
  end
  for _, k in ipairs{1.5, 2, '3', number} do
    for _, l in ipairs{0.5, 4, '5', number} do
      for _, x in ipairs{0.25, 3} do
        log = {}
        say(less({k = k}, {l = l}, x, 2), more({k = k}, {l = l}, x, 2.5), sum({k = k}, {l = l}, x), table.concat(log))
        log = {}
        say(add({k = k}, x), sub({k = k}, x), table.concat(log))
        say(both({k = k}, {l = l}, x))
      end
    end
  end
  -- names that are found behind the object, written into it
  local class = {k = 7.5, l = 1.5}; class.__index = class
  local o, p = setmetatable({}, class), setmetatable({other = 1}, class)
  say(sum(o, p, 2.0), rawget(o, 'k'), less(p, p, 1, 1), rawget(p, 'k'), class.k)
  -- who is asked where nothing stands
  local seen = setmetatable({}, {__index = function(t, n) return 1.25 end, __newindex = function(t, n, v) log[#log + 1] = n .. v end})
  log = {}; say(add(seen, 1), sum(seen, seen, 2), rawget(seen, 'k'), table.concat(log, ','))
  -- the object changes while the sum is made
  local a = {k = 1.5}
  local odd = setmetatable({}, {__mul = function() a.k = nil; a.z = 1; setmetatable(a, {__newindex = function(t, n, v) rawset(t, 'new', v) end}); return 2.5 end})
  say(sum(a, {l = odd}, 1.5), a.k, a.new, a.z)
  -- objects that grew have their fields elsewhere
  local big = {k = 1.5} for i = 1, 40 do big['f' .. i] = i end big.l = 2.5
  say(sum(big, big, 2.0), less(big, big, 1, 3), big.k)
  say(add({k = 0 / 0}, 1) ~= 1, add({k = math.maxinteger}, 1), sub({k = math.mininteger}, 1), add({k = 2 ^ 53}, 1) == 2 ^ 53)
  local function fails(...) local ok, why = pcall(...); say(ok, (tostring(why):match('attempt to %a+ ?%a* %a+ %a+ %a+ value'))) end
  fails(add, {}, 1); fails(add, nil, 1); fails(sum, {k = 1}, {}, 2); fails(sum, {k = 1}, 5, 2); fails(less, {k = {}}, {l = 1}, 2, 3)
end
-- lists in an object, at places that are worked out, when the list, the place or what stands there is none
local function all(o, a, b) return o.x[a] and o.y[b + a] and o.z[b - a + 8] end
local function put(o, a, b, v) o.x[a] = v o.y[b + a] = v o.z[b - a + 8] = v return o.y[b - a] end
local function row() return setmetatable({1, false, 3, '4', 5.5}, {__index = function(_, k) log[#log + 1] = 'r' .. tostring(shown(k)) return k ~= 9 and 'at' end, __newindex = function(_, k, v) log[#log + 1] = 'w' .. tostring(shown(k)) end}) end
local place = setmetatable({}, {__add = function(a, b) log[#log + 1] = 'add' return 2 end, __sub = function(a, b) log[#log + 1] = 'sub' return 3 end})
local o = {x = {}, y = {}, z = {}}
for i = 1, 16 do o.x[i] = i ~= 7 o.y[i] = i ~= 9 and i o.z[i] = i end
for i = 1, 300 do all(o, i % 8 + 1, i % 5 + 1) put(o, i % 8 + 1, i % 5 + 1, i % 3 > 0) end
for _, o in ipairs{o, {x = row(), y = row(), z = row()}, {x = 'text', y = {1, 2, 3}, z = {}}, {x = {1, 2, 3}, z = {1}}, {x = {true, true}, y = {4, 5, 6}, z = 7}} do
  for _, a in ipairs{1, 2, 2.0, 1.5, '1', -3, place} do
    for _, b in ipairs{1, 3, 0.5, '2'} do
      log = {}
      local fine, got = pcall(all, o, a, b)
      local wrote, back = pcall(put, o, a, b, true)
      say(fine, fine and tostring(shown(got)), wrote, wrote and tostring(shown(back)), table.concat(log, ' '))
    end
  end
end
