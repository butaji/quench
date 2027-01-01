-- What known programs are made of, for apps.py: `--- COMPLEXITY NAME`, then the text. Behind some `kept` stands: those make data at the start
-- that lives as long as the program, and STEP is called once a round. The others stand in a function: GOT takes what comes out.
-- @c is a small number, @f a fraction, SMALL how often a loop goes round, SEED a whole number of the function around it: others in each program.

--- XS Mandelbrot
local r, k, cr, ci = 0.0, 0, @f % 1.0 - 0.5, 0.@c
local im = 0.0
while k < SMALL do
  local z = r * r - im * im + cr
  im = 2.0 * r * im + ci
  r = z
  k = k + 1
  if r * r + im * im > 4.0 then break end
end
GOT = k
--- S Sieve
local flags = {}
for at = 1, SMALL * 4 do flags[at] = true end
for at = 2, #flags do
  if flags[at - 1] then
    GOT = GOT + 1
    local k = at + at
    while k <= #flags do flags[k - 1] = false k = k + at end
  end
end
--- S Queens
local rows, maxs, mins = {}, {}, {}
for at = 1, 8 do rows[at], maxs[at], mins[at] = true, true, true end
for at = 9, 16 do maxs[at], mins[at] = true, true end
local function place(c)
  for r = 1, 8 do
    if rows[r] and maxs[c + r - 1] and mins[c - r + 8] then
      rows[r], maxs[c + r - 1], mins[c - r + 8] = false, false, false
      GOT = GOT + r
      if c == 1 + @c % 3 or place(c + 1) then return true end
      rows[r] = true maxs[c + r - 1] = true mins[c - r + 8] = true
    end
  end
  return false
end
place(1)
--- S Permute
local v = {}
local function permute(n)
  GOT = GOT + 1
  if n ~= 0 then
    local n1 = n - 1
    permute(n1)
    for at = n1, 0, -1 do v[n1 + 1], v[at + 1] = v[at + 1], v[n1 + 1] permute(n1) v[n1 + 1], v[at + 1] = v[at + 1], v[n1 + 1] end
  end
end
for at = 1, 6 do v[at] = at * @c end
permute(2 + @c % 2)
GOT = GOT + v[2]
--- M Towers
local piles, moved = {}, 0
local function push(disk, pile) local top = piles[pile] if top and disk.size >= top.size then error('too big') end disk.next = top piles[pile] = disk end
local function pop(pile) local top = piles[pile] piles[pile] = top.next top.next = nil return top end
local function move(n, from, to) if n == 1 then push(pop(from), to) moved = moved + 1 return end
local other = 6 - from - to move(n - 1, from, other) push(pop(from), to) moved = moved + 1 move(n - 1, other, to) end
for at = 4, 1, -1 do push({size = at}, 1) end
move(2 + @c % 3, 1, 2)
GOT = moved
--- M Bounce
local seed, balls = SEED & 0xffff, {}
local function random() seed = (seed * 1309 + 13849) & 65535 return seed end
for at = 1, 5 do balls[at] = {x = random() % 500, y = random() % 500, xv = random() % 300 - 150, yv = random() % 300 - 150} end
for _ = 1, SMALL do
  for at = 1, #balls do
    local ball = balls[at]
    ball.x = ball.x + ball.xv ball.y = ball.y + ball.yv
    if ball.x > 500 then ball.x = 500 ball.xv = 0 - math.abs(ball.xv) GOT = GOT + 1 end
    if ball.x < 0 then ball.x = 0 ball.xv = math.abs(ball.xv) GOT = GOT + 1 end
    if ball.y > @c * 5 then ball.y = @c * 5 ball.yv = -ball.yv GOT = GOT + 1 end
  end
end
--- M List
local function list(n) if n == 0 then return nil end return {value = n, next = list(n - 1)} end
local function shorter(a, b) while b do if not a then return true end a, b = a.next, b.next end return false end
local function tail(a, b, c) if shorter(b, a) then return tail(tail(a.next, b, c), tail(b.next, c, a), tail(c.next, a, b)) end return c end
local last = tail(list(5 + @c % 2), list(4), list(2))
while last do GOT = GOT + last.value last = last.next end
--- M NBody
local bodies = {}
for at = 1, 4 do bodies[at] = {x = at * 1.5, y = at * 0.5, z = @c / at, vx = 0.0, vy = 0.125, vz = 0.0, mass = at * 0.25} end
for _ = 1, 3 do
  for at = 1, #bodies do
    local one = bodies[at]
    for k = at + 1, #bodies do
      local two = bodies[k]
      local dx, dy, dz = one.x - two.x, one.y - two.y, one.z - two.z
      local square = dx * dx + dy * dy + dz * dz
      local size = 0.01 / (square * math.sqrt(square) + 1.0)
      one.vx = one.vx - dx * two.mass * size one.vy = one.vy - dy * two.mass * size one.vz = one.vz - dz * two.mass * size
      two.vx = two.vx + dx * one.mass * size two.vy = two.vy + dy * one.mass * size two.vz = two.vz + dz * one.mass * size
    end
  end
  for _, one in ipairs(bodies) do one.x = one.x + 0.01 * one.vx one.y = one.y + 0.01 * one.vy one.z = one.z + 0.01 * one.vz end
end
GOT = bodies[1].x + bodies[2].vy < @c and 1 or 2
--- L Storage
local seed = SEED & 0xffff
local function tree(depth) GOT = GOT + 1 if depth == 1 then seed = (seed * 1309 + 13849) & 65535 return table.pack(seed % 10) end
local made = {} for at = 1, 4 do made[at] = tree(depth - 1) end return made end
local all = tree(2 + @c % 2)
GOT = GOT + #all
--- L Richards
local queue, held = nil, {}
local function append(packet, to) packet.link = nil if not to then return packet end local at = to while at.link do at = at.link end at.link = packet return to end
local tasks = {
function(work) if work then held[#held + 1] = work.datum end return 2 end, function(work) if work then work.datum = (work.datum + @c) % 26 end return 3 end, function() return 1 end}
for at = 1, 3 do queue = append({datum = at * @c, kind = at % 2, link = nil}, queue) end
local current, left = 1, SMALL
while left > 0 do
  left = left - 1
  local work = queue
  if work then queue = work.link if work.kind == 1 then queue = append(work, queue) end end
  current = tasks[current](work)
end
for _, datum in ipairs(held) do GOT = GOT + datum end
--- L DeltaBlue
local Constraint, Stay, Scale = {}, {}, {}
Constraint.__index, Stay.__index, Scale.__index = Constraint, Stay, Scale
setmetatable(Stay, Constraint) setmetatable(Scale, Constraint)
function Constraint:satisfied() return self.strength < @c end
function Stay:execute() end
function Scale:execute() self.to.value = self.from.value * @c + 1 end
function Scale:satisfied() return true end
local variables, plan = {}, {}
for at = 1, 9 do variables[at] = {value = at} end
for at = 1, 8 do plan[at] = setmetatable({from = variables[at], to = variables[at + 1], strength = at}, at % 3 == 0 and Stay or Scale) end
for _ = 1, 3 do for at = 1, #plan do local one = plan[at] if one:satisfied() then one:execute() end end end
GOT = variables[9].value & 0xffff
--- XL Json
local text, at = '[@c,[1,22],{"a":' .. SEED % 100 .. ',"bc":[true,3]}]', 1
local value
local function items(close, with)
  local made = {}
  at = at + 1
  while text:sub(at, at) ~= close do
    if with then local stop = text:find('"', at + 1, true) made[text:sub(at + 1, stop - 1)] = true at = stop + 2 end
    made[#made + 1] = value()
    if text:sub(at, at) == ',' then at = at + 1 end
  end
  at = at + 1
  return made
end
value = function()
  local c = text:sub(at, at)
  if c == '[' then return items(']') elseif c == '{' then return items('}', true) elseif c == 't' then at = at + 4 return true end
  local from = at
  while true do c = text:byte(at) if not c or c < 48 or c > 57 then break end at = at + 1 end
  local n = tonumber(text:sub(from, at - 1))
  GOT = GOT + n
  return n
end
value()
--- XXL Havlak
local blocks, number, last = {}, {}, {}
for at = 1, 10 do blocks[at] = {name = at, out = {}, into = {}} end
local function edge(a, b) local from, to = blocks[a], blocks[b] from.out[#from.out + 1] = to to.into[#to.into + 1] = from end
for at = 1, 9 do edge(at, at + 1) if at % (2 + @c % 3) == 0 then edge(at + 1, at - 1) end end
local function visit(block, n) number[block] = n local reached = n for _, to in ipairs(block.out) do if not number[to] then reached = visit(to, reached + 1) end end last[n] = reached return reached end
visit(blocks[1], 1)
local parent = {}
local function find(x) if parent[x] ~= x then parent[x] = find(parent[x]) end return parent[x] end
for _, block in ipairs(blocks) do parent[block] = block end
for _, block in ipairs(blocks) do for _, from in ipairs(block.into) do if number[from] >= number[block] and number[from] <= last[number[block]] then parent[find(from)] = find(block) end end end
for _, block in ipairs(blocks) do GOT = GOT + find(block).name end
--- XXL CD
local root, seed = nil, SEED & 0xffff
local function put(node, key, value)
  if not node then return {key = key, value = value} end
  if key < node.key then node.left = put(node.left, key, value) elseif key > node.key then node.right = put(node.right, key, value) else node.value = value end
  return node
end
local Vector = {}
Vector.__index = Vector
local function vector(x, y, z) return setmetatable({x = x, y = y, z = z}, Vector) end
function Vector:plus(o) return vector(self.x + o.x, self.y + o.y, self.z + o.z) end
function Vector:times(k) return vector(self.x * k, self.y * k, self.z * k) end
function Vector:dot(o) return self.x * o.x + self.y * o.y + self.z * o.z end
local at, by = vector(0.5, @c * 0.5, 1.0), vector(0.25, -0.5, 0.125)
for k = 1, SMALL do seed = (seed * 1309 + 13849) & 65535 at = at:plus(by:times(0.5)) root = put(root, seed % 64, at) end
local function walk(node) if node then walk(node.left) if node.value:dot(by) < @c * 0.25 then GOT = GOT + node.key end walk(node.right) end end
walk(root)
--- S Navier
-- V8-v7, NavierStokes: one field of fractions in a list, neighbours read by reckoned places
local size = 8
local row, cells, was = size + 2, {}, {}
for at = 1, row * row do cells[at], was[at] = 0.0, at % @c * 0.25 end
for _ = 1, 3 do
  for y = 1, size do
    local at = y * row + 2
    local left = cells[at - 1]
    for _ = 1, size do
      left = (was[at] + 0.5 * (left + cells[at + 1] + cells[at - row] + cells[at + row])) / 3.0
      cells[at] = left
      at = at + 1
    end
  end
end
GOT = math.floor(cells[row * 3 + 4] * 1000.0)
--- S Crypto
-- V8-v7, Crypto: long numbers of 28 bits a place, multiplied and carried
local a, b, r = {}, {}, {}
for at = 1, 8 do a[at], b[at], r[at], r[at + 8] = (SEED * 7919 + at * 104729) & 0xfffffff, (SEED * 31 + at * @c) & 0xfffffff, 0, 0 end
for i = 1, 8 do
  local carry, x = 0, a[i]
  for j = 1, 8 do
    local low = x * (b[j] & 0x3fff) + ((x * (b[j] >> 14) & 0x3fff) << 14) + r[i + j - 1] + carry
    carry = (low >> 28) + (x * (b[j] >> 14) >> 14)
    r[i + j - 1] = low & 0xfffffff
  end
  r[i + 8] = carry
end
GOT = (r[1] ~ r[9]) & 0xffffff
--- S Sha
-- JetStream, crypto-sha1 and md5: words that turn and wrap
local function turned(x, n) return (x << n | x >> (32 - n)) & 0xffffffff end
local words, a, b, c, d = {}, 0x67452301, 0xefcdab89, 0x98badcfe, 0x10325476
for at = 1, 16 do words[at] = (SEED * at * 2654435761) & 0xffffffff end
for at = 17, 40 do words[at] = turned(words[at - 3] ~ words[at - 8] ~ words[at - 14] ~ words[at - 16], 1) end
for at = 1, 40 do
  local f = at < 20 and (b & c | ~b & d) or b ~ c ~ d
  a, b, c, d = (turned(a, 5) + f + words[at] + @c) & 0xffffffff, a, turned(b, 30), c
end
GOT = a & 0xffffff
--- S Fannkuch
-- JetStream, fannkuch: short lists turned round in place
local p, q, count, n = {}, {}, {}, 5
for at = 1, n do p[at], count[at] = at, at end
local r = n
local turns = 0
while turns < SMALL * 2 do
  while r ~= 1 do count[r] = r r = r - 1 end
  for at = 1, n do q[at] = p[at] end
  local flips, k = 0, q[1]
  while k ~= 1 do
    for at = 1, k // 2 do q[at], q[k - at + 1] = q[k - at + 1], q[at] end
    flips, k = flips + 1, q[1]
  end
  if flips > GOT then GOT = flips end
  turns = turns + 1
  repeat
    r = r + 1
    if r > n then turns = 1 << 30 break end
    local first = p[1]
    for at = 1, r - 1 do p[at] = p[at + 1] end
    p[r] = first
    count[r] = count[r] - 1
  until count[r] > 0
end
--- S Spectral
-- JetStream, spectral-norm: a call for each number, divisions of whole numbers that give fractions
local function part(i, j) return 1.0 / ((i + j) * (i + j + 1) / 2 + i + 1) end
local u, v = {}, {}
for at = 1, 8 do u[at] = 1.0 end
for turn = 1, 2 do
  for i = 1, 8 do
    local all = 0.0
    for j = 1, 8 do all = all + (turn == 1 and part(i - 1, j - 1) or part(j - 1, i - 1)) * u[j] end
    v[i] = all
  end
  u, v = v, u
end
GOT = math.floor(u[@c % 8 + 1] * 100000.0)
--- S Cube
-- JetStream, 3d-cube: a list of lists, multiplied
local function times(a, b)
  local out = {}
  for i = 1, 4 do
    local one, from = {}, a[i]
    for j = 1, 4 do one[j] = from[1] * b[1][j] + from[2] * b[2][j] + from[3] * b[3][j] + from[4] * b[4][j] end
    out[i] = one
  end
  return out
end
local turn = math.rad(SEED % 90)
local m = times({{1, 0, 0, 0}, {0, math.cos(turn), -math.sin(turn), 0}, {0, math.sin(turn), math.cos(turn), 0}, {0, 0, 0, 1}}, {{1, 0, 0, @c}, {0, 1, 0, 2.5}, {0, 0, 1, 3}, {0, 0, 0, 1}})
m = times(m, m)
GOT = math.floor((m[2][4] + m[3][3]) * 1000.0) & 0xffffff
--- S Kinds
-- A variable and a list that hold whole numbers for long, then fractions: what was guessed of them ends late
local all, list = 0, {}
for at = 1, SMALL do
  list[at] = at * @c
  if at == SMALL - 1 then list[at] = at + 0.5 end
  all = all + list[at]
end
GOT = math.floor(all * 2)
--- S Wraps
-- Whole numbers that pass the end, signs in // and %, shifts past the width, equal numbers of both kinds
local x = math.maxinteger - SEED % 7
for at = 1, SMALL do
  x = x + at * @c
  GOT = GOT + (x % 7) + (x // 1000003) % 5 + (-at // 3) + (-at % 3) + (1 << at * 8 >> 3 & 1)
  if x == x + 0.0 then GOT = GOT + 1 end
end
GOT = GOT & 0xffffff
--- M Ray
-- V8-v7, RayTrace: small vectors made and dropped, objects behind objects
local function vector(x, y, z) return {x = x, y = y, z = z} end
local function dot(a, b) return a.x * b.x + a.y * b.y + a.z * b.z end
local balls = {}
for at = 1, 4 do balls[at] = {centre = vector(at - 2.5, at * 0.25, 5.0 + at), size = 0.5 + at / 8, colour = {red = at * 16, green = at * @c}} end
local from = vector(0.0, 0.0, 0.0)
for x = -2, 2 do
  for y = -1, 1 do
    local way = vector(x * 0.4, y * 0.3, 1.0)
    local long = math.sqrt(dot(way, way))
    way = vector(way.x / long, way.y / long, way.z / long)
    local near, hit = math.huge, nil
    for _, ball in ipairs(balls) do
      local off = vector(from.x - ball.centre.x, from.y - ball.centre.y, from.z - ball.centre.z)
      local b = dot(off, way)
      local under = b * b - dot(off, off) + ball.size * ball.size
      if under > 0.0 then
        local far = -b - math.sqrt(under)
        if far > 0.0 and far < near then near, hit = far, ball end
      end
    end
    if hit then GOT = GOT + hit.colour.red + math.floor(near) end
  end
end
--- M Earley
-- V8-v7, EarleyBoyer: pairs, names for symbols, a tree rewritten by rules until none fits
local function pair(head, tail) return {head = head, tail = tail} end
local function rewritten(x)
  if type(x) ~= 'table' then return x end
  local head, tail = rewritten(x.head), rewritten(x.tail)
  if head == 'plus' and type(tail) == 'table' and tail.head == 'zero' then GOT = GOT + 1 return tail.tail end
  if head == 'if' and type(tail) == 'table' and tail.head == 'true' then GOT = GOT + 2 return tail.tail end
  return pair(head, tail)
end
local term = 'zero'
for at = 1, SMALL do
  if at % 3 == 0 then term = pair('plus', pair('zero', term)) elseif at % 3 == 1 then term = pair('if', pair(at % @c == 0 and 'true' or 'false', term)) else term = pair(term, at) end
end
rewritten(term)
--- M Basic
-- JetStream, Basic and gbemu: an interpreter in the program, operations in a list of functions and in a chain of tests
local code = {1, 0, @c, 1, 1, 0, 2, 1, 1, 3, 0, 0, 4, 0, 7, 5, 0, 0}
local held, pc = {0, 0}, 1
local does = {
  function(a, b) held[a + 1] = b end,
function(a, b) held[a + 1] = held[a + 1] + b * 3 end}
while true do
  local op, a, b = code[pc], code[pc + 1], code[pc + 2]
  pc = pc + 3
  if op <= 2 then does[op](a, b)
  elseif op == 3 then held[a + 1] = held[a + 1] - 1
  elseif op == 4 then if held[a + 1] > 0 then pc = b end
  else break end
end
GOT = held[2]
--- M Layouts
-- Objects with the same fields that came in another order, or later, or went: one place reads them all
local some = {}
for at = 1, 8 do
  local one = at % 4 == 0 and {a = at, b = 2, c = 3} or at % 4 == 1 and {c = at, a = 1} or at % 4 == 2 and {b = at, c = 2.5, a = 4} or {a = 'text', d = true}
  if at % 3 == 0 then one.late = at end
  if at % 5 == 0 then one.a = nil end
  some[at] = one
end
for _ = 1, 2 do
  for _, one in ipairs(some) do
    local a, c = one.a, one.c
    GOT = GOT + (type(a) == 'number' and a or @c) + (c and math.floor(c) or 0) + (one.late or 0)
  end
end
--- M Lists
-- A table as a list and as a map: it grows at both ends, has holes, shrinks, and takes fractions and truths as keys
local t = {}
for at = 1, SMALL do t[at] = at end
for at = 0, -3, -1 do t[at] = at * @c end
t[SMALL + 5], t[0.5], t[true], t[2.0] = 7, 8, 9, SEED % 100
for at = SMALL, 3, -1 do GOT = GOT + t[at] t[at] = nil end
table.insert(t, 1, 11) table.insert(t, 12)
GOT = (GOT + t[1] + t[3] + t[0] + t[0.5] + t[true] + table.remove(t) + table.remove(t, 1)) & 0xffffff
--- M Base64
-- JetStream, base64: letters out of numbers, a text put together and read again
local letters = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'
local out = {}
for at = 1, 4 do
  local three = (SEED * 65599 + at * @c * 257) & 0xffffff
  for shift = 18, 0, -6 do local k = (three >> shift & 63) + 1 out[#out + 1] = letters:sub(k, k) end
end
local text = table.concat(out)
for at = 1, #text do GOT = (GOT * 3 + text:byte(at)) & 0xffffff end
--- M Deep
-- Calls far down, with something to do on the way back, and two functions that call each other
local even, odd
function even(n) if n == 0 then return true end return odd(n - 1) end
function odd(n) if n == 0 then return false end return even(n - 1) end
local function down(n, a, b) if n == 0 then return a - b end local r = down(n - 1, b + n, a) return r % 2 == 0 and r // 2 or r + 1 end
GOT = down(SMALL * 8, SEED & 0xff, @c) + (even(SMALL) and 1 or 0)
--- L Shapes
-- Six classes behind one call: what runs is known only when it runs; one method is replaced while it is in use
local classes = {}
for at = 1, 6 do
  local class = {} class.__index = class
  function class.new(n) return setmetatable({n = n, kind = at}, class) end
  if at % 2 == 0 then function class:area() return self.n * at end else function class:area() return self.n + at end end
  classes[at] = class
end
local shapes = {}
for at = 1, 12 do shapes[at] = classes[(at * 5 + @c) % 6 + 1].new(at) end
for turn = 1, 2 do
  for _, one in ipairs(shapes) do GOT = GOT + one:area() end
  if turn == 1 then classes[2].area = function(self) return self.n - 1 end end
end
--- L Chain
-- A method six classes up, and a field that only the last one has
local base = {depth = @c, name = 'base'}
base.__index = base
function base:far(n) return self.depth + n end
local class = base
for _ = 1, 5 do class = setmetatable({}, class) class.__index = class end
local one = setmetatable({own = 1}, class)
for at = 1, SMALL do GOT = GOT + one:far(at) + one.own end
one.depth = 1
GOT = GOT + one:far(1)
--- L Promises
-- JetStream, doxbee: small functions that wait in a queue, each makes the next
local queue, first = {}, 1
local function later(f) queue[#queue + 1] = f end
local function step(n, done) later(function() if n == 0 then done(GOT) else GOT = GOT + n step(n - 1, done) end end) end
for at = 1, 3 do step(at + @c % 5, function(n) GOT = GOT + n % 7 end) end
while queue[first] do local f = queue[first] queue[first] = false first = first + 1 f() end
--- L Globals
-- Names that are nobody's locals: counted in _ENV, read through _G, hidden by an _ENV of its own
everybodys = (everybodys or 0) % 1000 + 1
for at = 1, SMALL do everybodys = everybodys + at end
_G['key' .. SEED % 5] = everybodys
local function within() local _ENV = {n = @c} n = n + 1 return n end
GOT = everybodys + _G['key' .. SEED % 5] + within()
--- XL Tokens
-- JetStream, babylon and typescript: a text taken apart letter by letter, words told from names, a tree made of them
local text, at = 'let a1 = (b + ' .. SEED % 1000 .. ') * c ; if x then y = a1 - @c end', 1
local words, seen = {let = 1, ['if'] = 2, ['then'] = 3, ['end'] = 4}, {}
while at <= #text do
  local c = text:byte(at)
  if c == 32 then at = at + 1
  elseif c >= 97 and c <= 122 then
    local from = at
    repeat at = at + 1 c = text:byte(at) until not c or not (c >= 97 and c <= 122 or c >= 48 and c <= 57)
    local word = text:sub(from, at - 1)
    seen[#seen + 1] = {kind = words[word] and 'word' or 'name', text = word, at = from}
  elseif c >= 48 and c <= 57 then
    local n = 0
    while c and c >= 48 and c <= 57 do n = n * 10 + c - 48 at = at + 1 c = text:byte(at) end
    seen[#seen + 1] = {kind = 'number', value = n, at = at}
  else seen[#seen + 1] = {kind = text:sub(at, at), at = at} at = at + 1 end
end
for _, one in ipairs(seen) do GOT = GOT + (one.value or #one.kind) + (words[one.text or ''] or 0) end
--- XL Maps
-- JetStream, hash-map: keys made while the program runs, counted, changed and taken out
local map, many = {}, 0
for at = 1, SMALL do
  local key = 'k' .. (at * @c + SEED) % 17
  if map[key] then map[key] = map[key] + at else map[key] = at many = many + 1 end
  if at % 4 == 0 then map['k' .. at % 17] = nil end
end
for key, n in pairs(map) do GOT = GOT + #key * n end
GOT = GOT + many
--- XL Buffer
-- JetStream, string-unpack-code and lz-string: a dictionary of pieces that grows while a text is packed
local text, known, many, now = ('abcab' .. SEED % 10):rep(4), {}, 0, ''
local out = {}
for c in text:gmatch('.') do if not known[c] then many = many + 1 known[c] = many end end
for at = 1, #text do
  local c = text:sub(at, at)
  if known[now .. c] then now = now .. c else out[#out + 1] = known[now] many = many + 1 known[now .. c] = many now = c end
end
for _, n in ipairs(out) do GOT = (GOT * @c + n) & 0xffffff end
--- XXL Proxy
-- JetStream, proxy: each read and write of a table goes through functions
local hidden, reads, writes = {n = 1}, 0, 0
local proxy = setmetatable({}, {
    __index = function(_, key) reads = reads + 1 return hidden[key] or 0 end,
    __newindex = function(_, key, value) writes = writes + 1 if value then hidden[key] = value % 1000003 end end,
    __pairs = function() return next, hidden, nil end,
__len = function() return writes end})
for at = 1, SMALL do proxy.n = proxy.n * @c + at proxy[at % 4] = proxy.n end
for _, value in pairs(proxy) do GOT = GOT + value end
GOT = (GOT + reads + #proxy) & 0xffffff
--- XXL Sorts
-- Lists of objects sorted by what a function says, a list sorted by itself, and both searched
local list, plain = {}, {}
for at = 1, SMALL do local key = (at * 7919 + SEED) % 101 list[at] = {key = key, name = 'n' .. key % 10} plain[at] = key / 2 end
table.sort(list, function(a, b) if a.name ~= b.name then return a.name < b.name end return a.key > b.key end)
table.sort(plain)
local low, high = 1, #plain
while low < high do local mid = (low + high) // 2 if plain[mid] < @c then low = mid + 1 else high = mid end end
GOT = list[1].key * 3 + list[#list].key + low
--- XXL Passes
-- Arguments handed on as they come, in any number, and results counted
local function passes(f, ...) return f(...) end
local function kept(...) local n = select('#', ...) if n > 2 then return n, (select(n, ...)) end return n, ... end
local function all(...) local sum = 0 for _, x in ipairs({...}) do sum = sum + x end return sum, ... end
for at = 1, 4 do
  local n, x = passes(kept, at, nil, at * @c)
  local sum, a, b = passes(all, at, n, x, 1)
  GOT = GOT + n + x + sum + a + b + (select('#', passes(all)))
end
--- XXL Dates
-- JetStream, date-format: numbers written out, in a form each, and read again
for at = 1, 4 do
  local day = (SEED * 31 + at * @c) % 36524
  local year, rest = 1970 + day // 365, day % 365
  local text = string.format('%04d-%02d-%02d %s', year, rest // 31 + 1, rest % 31 + 1, at % 2 == 0 and 'even' or 'odd')
  local y, m, d = text:match('^(%d+)%-(%d+)%-(%d+)')
  GOT = GOT + y + m * 31 + d + #text
end
GOT = math.tointeger(GOT)
--- XXXL Patterns
-- V8-v7, RegExp, and JetStream, regex-dna: patterns with captures and classes, replaced by a function and by a table
local text = ('agggtaaa|ttta[cgt]cct ' .. SEED % 1000 .. ' x=@c, y = 22; '):rep(2)
GOT = GOT + select(2, text:gsub('a+', function(s) return #s > 2 and s:upper() or nil end))
for key, value in text:gmatch('(%w+)%s*=%s*(%w+)') do GOT = GOT + #key * tonumber(value) end
local changed = text:gsub('[cgt]', {c = '<4>', g = '<3>'})
GOT = GOT + #changed + (text:find('%f[%d]%d+') or 0) + #text:match('%b[]')
--- XXXL Generators
-- JetStream, sync-fs and generators: coroutines that read from one another, one of them left in the middle
local function numbers(n) return coroutine.wrap(function() for at = 1, n do coroutine.yield(at) end end) end
local function only(from, k) return coroutine.wrap(function() for x in from do if x % k ~= 0 then coroutine.yield(x, k) end end end) end
for x, k in only(only(numbers(SMALL), 2), 3) do GOT = GOT + x * k end
local left = coroutine.create(function(a) local b = coroutine.yield(a + 1) error(b, 0) end)
local _, x = coroutine.resume(left, @c)
local fine, why = coroutine.resume(left, 'over')
GOT = GOT + x + (fine and 1 or #tostring(why)) + #coroutine.status(left)
--- XXXL Faults
-- Errors thrown through several calls, of each kind, caught where the loop is
local function deep(n, what) if n == 0 then if what == 0 then error('text', 0) elseif what == 1 then error({code = @c}) elseif what == 2 then local none return none.field end return 5 end return (deep(n - 1, what)) end
for at = 1, 8 do
  local fine, x = pcall(deep, 3, at % 4)
  GOT = GOT + (fine and x or type(x) == 'table' and x.code or #x // 100 + 4)
end
local _, n = xpcall(deep, function(x) return type(x) == 'table' and x.code + 1 or 0 end, 2, 1)
GOT = GOT + n
--- XS Counter kept
-- A few numbers that outlive the rounds
local count, real = 0, 0.5
function STEP(seed)
  count = (count + seed * @c) & 0xffff
  real = real * 0.75 + count
  return math.floor(real)
end
--- XS Tables kept
-- A heavy start: what is looked up later is reckoned at once
local crc, sine = {}, {}
for at = 0, 255 do
  local c = at
  for _ = 1, 8 do if c & 1 ~= 0 then c = 0xedb88320 ~ c >> 1 else c = c >> 1 end end
  crc[at] = c
  sine[at] = math.sin(at * math.pi / 128.0)
end
function STEP(seed)
  local c = 0xffffffff
  for at = 1, 16 do c = crc[(c ~ seed * at) & 255] ~ c >> 8 end
  return (c & 0xffff) + math.floor(sine[seed & 255] * 100.0)
end
--- S Arrays kept
-- JetStream, mandreel and gcc-loops: one large list of whole numbers as the memory of a program, one of fractions
local memory, floats, top = {}, {}, 2048
for at = 0, top - 1 do memory[at] = at * @c & 0xff end
for at = 1, 512 do floats[at] = at / 4 end
function STEP(seed)
  local at, all = seed * 64 & top - 1, 0
  for k = 0, 63 do local p = at + k & top - 1 memory[p] = memory[p] + memory[p ~ 1] & 0xff all = all + memory[p] end
  for k = 2, 128 do floats[k] = (floats[k] + floats[k - 1]) * 0.5 end
  return all + math.floor(floats[64])
end
--- M Registry kept
-- A start that makes many small objects with names and hangs them together; a round asks for a few
local all, by = {}, {}
for at = 1, 400 do
  local one = {name = 'item' .. at, rank = at * 7 % 31, tags = {at % 3, at % 5}, on = at % 2 == 0}
  all[at], by[one.name] = one, one
  one.before = all[at - 1]
end
function STEP(seed)
  local one, n = by['item' .. seed % 400 + 1], 0
  for _ = 1, 8 do if not one then break end n = n + one.rank + one.tags[2] one = one.before end
  return n
end
--- M Lives kept
-- Much lives for long, and each round makes some that die at once and some that replace old ones
local ring, at = {}, 0
for k = 1, 1500 do ring[k] = {id = k, next = ring[k - 1], data = {k, k + 1}} end
for k = 1, 1500 do ring[k].next = nil end
function STEP(seed)
  local n = 0
  for k = 1, 12 do
    at = at % #ring + 1
    local short = {seed, k, {seed + k}}
    n = n + short[3][1]
    if k % 4 == 0 then n = n + ring[at].id ring[at] = {id = (seed + k) & 0xfff, data = {k, n & 0xff}} end
  end
  return n
end
--- L Closures kept
-- Functions made by functions, each with values of its own that change
local made = {}
local function counter(by) local n = 0 return function(x) n = (n + by * x) & 0xffff return n end, function() return n end end
for at = 1, 64 do local add, get = counter(at) made[at] = {add = add, get = get} end
function STEP(seed)
  local one, other = made[seed % 64 + 1], made[seed * @c % 64 + 1]
  for x = 1, 8 do one.add(x) other.add(one.get()) end
  return other.get()
end
--- L Splay kept
-- V8-v7, Splay: a tree that is turned at each access, with new nodes and old ones taken out
local root, many = nil, 0
local function splay(key)
  if not root then return end
  local side = {}
  local left, right, now = side, side, root
  while true do
    if key < now.key then
      if not now.left then break end
      if key < now.left.key then local up = now.left now.left = up.right up.right = now now = up if not now.left then break end end
      right.left = now right = now now = now.left
    elseif key > now.key then
      if not now.right then break end
      if key > now.right.key then local up = now.right now.right = up.left up.left = now now = up if not now.right then break end end
      left.right = now left = now now = now.right
    else break end
  end
  left.right, right.left = now.left, now.right
  now.left, now.right = side.right, side.left
  root = now
end
local function insert(key)
  splay(key)
  if root and root.key == key then return end
  local node = {key = key, value = {array = {0, 1, 2, key}, text = 'for key ' .. key % 50}}
  if root then if key > root.key then node.left, node.right, root.right = root, root.right, nil else node.right, node.left, root.left = root, root.left, nil end end
  root = node many = many + 1
end
local function remove(key)
  splay(key)
  if not root or root.key ~= key then return 0 end
  local right, n = root.right, root.value.array[4]
  if root.left then root = root.left splay(key) root.right = right else root = right end
  many = many - 1
  return n
end
for at = 1, 300 do insert(at * 7919 % 4001) end
function STEP(seed)
  local n = 0
  for k = 1, 4 do insert((seed * 31 + k * 997) % 4001) n = n + remove((seed * 17 + k * @c) % 4001) end
  return n + many
end
--- XL Cache kept
-- Texts as keys of a map that is emptied when it is full; the same answer comes from it or is worked out again
local cache, many = {}, 0
function STEP(seed)
  local n = 0
  for k = 1, 6 do
    local key = seed % 300 .. ':' .. k * @c
    local value = cache[key]
    if not value then
      value = #key * k + seed % 300
      many = many + 1
      if many > 500 then cache, many = {}, 0 end
      cache[key] = value
    end
    n = n + value
  end
  return n
end
--- XL Log kept
-- Text that grows, is cut, and is put together from parts
local lines, text = {}, ''
function STEP(seed)
  lines[#lines + 1] = ('%d;%s'):format(seed, seed % 2 == 0 and 'even' or 'odd')
  text = text .. lines[#lines]:sub(1, 3)
  if #lines > 40 then text = table.concat(lines, '\n', 30) lines = {} end
  if #text > 400 then text = text:sub(-50) end
  return #text + (text:byte(#text // 2 + 1) or 0)
end
--- XXL Loaded kept
-- JetStream, code-load: program text that is made, read and run at the start
local parts = {'local held = ...\nlocal all = {}'}
for at = 1, 12 do parts[#parts + 1] = ('all[%d] = function(n) held = (held + n * %d) & 0xffff return held end'):format(at, at + @c) end
parts[#parts + 1] = 'return all'
local all = assert(load(table.concat(parts, '\n'), 'made'))(7)
function STEP(seed) return all[seed % 12 + 1](seed) + all[1](1) end
--- XXL Weak kept
-- Tables that hold what nobody else does only as long as it lasts: what comes out is the same either way
local held, meta = setmetatable({}, {__mode = 'v'}), setmetatable({}, {__mode = 'k'})
function STEP(seed)
  local key = seed % 50
  local one = held[key]
  if not one then one = {value = key * @c} held[key] = one meta[one] = key + 1 end
  return one.value + meta[one]
end
--- XXXL Tasks kept
-- Coroutines that live through all rounds, each goes on a little in each
local tasks = {}
for at = 1, 8 do
  tasks[at] = coroutine.create(function(n)
      local held = at
      while true do
        for k = 1, at do held = (held * 3 + n + k) & 0xffff n = coroutine.yield(held) end
        if held % @c == 0 then held = at end
      end
  end)
end
function STEP(seed)
  local n = 0
  for at = 1, 8 do local _, x = coroutine.resume(tasks[at], seed) n = n + x end
  return n
end
