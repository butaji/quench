-- Loops that fill a list up to different ends, and loops with two ways to go on. All printed as by Lua 5.4.
local function sum(t) local s="" for i=1,24 do s=s..(t[i]==nil and "." or t[i] and "T" or "f") end return s end
local function new() local t={} for i=1,24 do t[i]=i<0 end return t end
for turn=1,30 do local print = turn == 30 and print or function() end for m=0,20 do
  local t=new() for i=3,m do t[i]=true end print("for",m,sum(t))
  t=new() local k=3 while k<=m do t[k]=true k=k+1 end print("le",m,sum(t))
  t=new() k=3 while k<m do t[k]=true k=k+1 end print("lt",m,sum(t))
  t=new() k=3 repeat t[k]=true k=k+1 until k>m print("rep",m,sum(t))
  t=new() k=3 repeat t[k]=true if k>=m then break end k=k+1 until false print("brk",m,sum(t))
  t=new() k=3 repeat t[k]=true if k>m then break end k=k+1 until false print("brk2",m,sum(t))
  t=new() k=3 while k<=m do t[k]=true k=k+2 end print("two",m,sum(t))
  t=new() for i=m,3,-1 do t[i]=true end print("down",m,sum(t))
end end
local function by(b, m, k, some)
  while true do
    if k > 0 then b[1] = b[1] * m k = k - 1
    elseif k < 0 then some = some or b[1] % m ~= 0 b[1] = b[1] // m k = k + 1
    else return some end
  end
end
local z = #arg
for i = 1, 30 do
  local b = {7}
  local r, s = by(b, 10, 3 + z, false), b[1]
  local q = by(b, 10, -4 - z, false)
  if i == 30 then print(r, s, q, b[1]) end
end

-- Loops compiled one after the other: what mix knew in one walk must not be there in the next.
local function chained(t, n)
  local c, k, i = 2, 1, 1
  while i <= n do t[k] = (t[i + 1] or (t[i + 2] or c)); i = i + 1 end
  return c, k, t[1]
end
for q = 1, 40 do
  local t = {}
  for i = 1, q % 9 * 3 do t[i] = i * 1.5 end
  local r = table.pack(pcall(chained, t, q % 25))
  if q % 9 < 3 then print(q, r[1], r[2], r[3], r[4]) end
end

-- What an inner loop makes is read at the start of the outer one's next round.
local function made(i) return {v = i} end
local function kept(n)
  local keep, s = nil, 0
  for i = 1, n do
    if keep then s = s + keep.v end
    for j = 1, 3 do
      local t, u = made(j * i), made(5)
      s = s + u.v; keep = t
    end
    s = s + made(77).v
  end
  return s
end
print(kept(2000 + #arg))

-- Tables that end with the round that makes them beside one that stays, and lists that outgrow the table they were made in.
local function rounds(n)
  local all, s = {}, 0
  for i = 1, n do
    local q, seen = {i}, {}
    for k = 1, i % 40 * 8 do q[#q + 1] = k; seen[k] = {v = k} end
    for k = 1, #seen do s = s + seen[k].v + q[k + 1] end
    if i % 9 == 0 then all[#all + 1] = {v = i, q = q} end
  end
  for i = 1, #all do s = s + all[i].v + #all[i].q + all[i].q[1] end
  return s
end
print(rounds(400 + #arg))
local function filled(n)
  local dist, q, h = {}, {1}, 1
  for i = 1, n do dist[i] = -1 end
  dist[1] = 0
  while h <= #q do
    local u = q[h]; h = h + 1
    for i = 1, 2 do
      local v = (u * 7 + i) % n + 1
      if dist[v] < 0 then dist[v] = dist[u] + 1; q[#q + 1] = v end
    end
  end
  return #q
end
print(filled(20000 + #arg))

-- A list has room for all its keys from the start: that doesn't put anything there. Only a loop that fills all of it does.
local G, some = {l = {}}, 3 + #arg * 0
for i = 1, some do G.l[i] = 5 end
G.l = {}
print(G.l[1], G.l[2], G.l[3])
local function part(n, odd)
  local t, u, s = {}, {}, 0
  for i = 1, 8 do if i % 2 == odd then t[i] = i end; if i < n then u[i] = i else u[i] = -i end end
  for i = 1, 8 do s = s * 3 + (t[i] or 100) + u[i] end
  local w = {}
  for i = 1, 8 do if i > n then break end; w[i] = 7 end
  return s, w[1], w[5], w[8]
end
print(part(4, 1)); print(part(8, 0))
local function cut(n, odd)
  local t = {}
  for i = 1, 8 do if i % 2 == odd then t[i] = i end end
  local w, v = {}, {}
  for i = 1, 8 do if i > n then break end; w[i] = 7 end
  for i = 1, 8 do if i == n then goto on end; v[i] = 3; ::on:: end
  return w[1], w[5], w[8], v[2], v[4], v[8]
end
for i = 1, 3 + #arg do print(cut(4 * (i % 2 + 1), 1)) end
-- keys that are known to be 1 or more, but not how large: the list may get another place
local to = {2, 3, 4, 5, 6, 7, 8, 1}
local function far(s, n)
  local d = {} for i = 1, 8 do d[i] = -1 end d[s] = 0
  for i = 1, n do local v = to[i] if d[v] == nil then return "lost" end if d[v] < 0 then d[v] = i end end
  return table.concat(d, " ")
end
for i = 1, 2 do print(far(i, #arg + 1 + i)) end
-- a list that goes into another table first and is filled there
local function grid(n, stop)
  local g = {}
  for y = 1, 3 do g[y] = {} for x = 1, 8 do if x == stop then break end; g[y][x] = x * y % 3 == 0 and n or x end end
  for y = 1, 3 do local r = {}; g[y + 3] = r; for x = 1, 8 do if x == n then g[y + 3] = {} end; g[y + 3][x] = x end end
  local s = "" for y = 1, 6 do s = s .. tostring(g[y][1]) .. tostring(g[y][3]) .. tostring(g[y][8]) .. " " end
  return s
end
for i = 1, 2 do print(grid(#arg + i, 9), grid(#arg + i * 2, 4 * i)) end

-- Rounds that don't need each other: worked out ahead for several counters at once. Loops inside that end early, late or on an answer from outside,
-- counters that begin below 0, jump, or leave early; ends that are no numbers.
local function rounds(a, n, flag)
  local s, t, e = 0, 0.0, 0
  for y = 0, 2 do
    local c = a * y - 1.5
    local x = -3
    while x < n do
      local d = x / 5.0 - 1.0
      local p, q, u, g = c, 0.0, x, 0
      for i = 1, 40 do
        local w = p * p - q * q + d
        q = 2.0 * p * q + c
        p = w
        u = (u * 1 + (i ~ x)) & 1023
        if p * p + q * q > 4.0 then g = i break end
      end
      if p ~= p then p = 9.0 end
      s = (s * 7 + u + g) % 1000003
      t = t * 0.5 + p + flag
      if g > 30 then e = e + 1 if e > 40 then break end end
      x = x + 1
    end
  end
  return s, string.format("%.14g", t), e
end
for k = 1, 30 do
  local s, t, e = rounds(k * 0.09, k, k % 3)
  print(k, s, t, e)
end

-- Grow a list with one named field into a sparse map, keeping both parts live.
local function check(n)
  local t = {n=n}
  t[1], t[2] = 11, 22
  for i=1,n do t[i*101] = {i} end
  for i=2,n,2 do t[i*101] = nil end
  for i=1,n do t[-i] = i end
  for i=1,n do
    local v = t[i*101]
    assert((i%2 == 0 and v == nil or i%2 == 1 and v[1] == i) and t[-i] == i)
  end
  assert(t.n == n and t[1] == 11 and t[2] == 22)
end
check(1000)

-- Empty, partial and complete batches must leave the gaps untouched.
for step = 1, 9 do
  for last = 0, 48 do
    local t = {}
    for i = 1, 56 do t[i] = true end
    local k = 2
    while k <= last do
      t[k] = false
      k = k + step
    end
    for i = 1, 56 do
      assert(t[i] == (i < 2 or i > last or (i - 2) % step ~= 0))
    end
  end
end

-- A loop reads a word of what stands in a field, which was a number when it began.
do
  local C, D = {}, {}
  D.__index = {}
  local function run(n)
    local o, p, s = setmetatable({b=1}, {}), setmetatable({c=1}, D), 0
    for i = 1, n do
      if p.d == nil then s = s + 3 end
      local q = o.c
      if q == nil then p.d = i end
      if i % 367 == 0 then setmetatable(o, D) end
    end
    return s, p.d
  end
  for _ = 1, 6 do assert(run(3000) == 3) end
end

-- Grow across a leading hole, then join the list and the integer keys in the map.
local sparse = {}
for i = 2, 1025 do sparse[i] = i end
sparse[1000000] = false
collectgarbage()
assert(sparse[1] == nil and sparse[1000000] == false)
sparse[1] = 1
sparse[1000000] = nil
assert(#sparse == 1025)
for i = 1, 1025 do assert(sparse[i] == i) end
-- This program uses a temporary region. A single request can exceed the other half.
do
  local n = 36000000 + #arg
  assert(#string.rep("x", n) == n)
end

-- A loop in an `else` is entered while it runs and goes on behind the whole `if`; what it takes a value for may turn out wrong later.
local function grown(n, t)
  local sum, text = 0, ""
  if n < 0 then return "none"
  else
    for round = 1, 3 do
      for i = 1, n do sum = sum + t[i % 4 + 1] * 2 end
      if round == 1 then t[2] = 0.5 elseif round == 2 then t[3] = "7" end
      text = text .. round
    end
  end
  return text .. " " .. sum
end
print(grown(20000, {1, 2, 3, 4}))
print(grown(20000, {0.25, 2, 3, 4}))
print(grown(-1))

-- Both jumps must fit the loop's range, including the one outside its initial interval.
do
  local k, i, large = #arg % 3 + 1, 0, 0
  ::again::
  if k > 3 then large = large + 1 end
  i = i + 1
  if i % 2 == 1 then k = k % 3 + 1 goto again end
  if i <= 2000 then k = 9 goto again end
  assert(large == 1000)
end

-- A fresh list can be born filled. A conditional write or a computed value still needs its loop.
local function filled()
  local t = {}
  for i = 1, 513 do t[i] = "x" end
  t[257] = "y"
  assert(#t == 513 and t[1] == "x" and t[257] == "y" and t[513] == "x")
  local u = {}
  for i = 1, 9 do if i ~= 2 then u[i] = i end end
  assert(u[1] == 1 and u[2] == nil and u[9] == 9)
end
for i = 1, 100 do filled() end

-- The constant dies at the store, but the index is still read afterwards.
local function written(t, k)
  local i = k - 1
  t[i] = false
  return i
end
for k = 2, 100 do assert(written({}, k) == k - 1) end

-- A hit can change the very next byte. Check both parities of the last hit.
local function scan(n)
  local t = {}
  for i = 1, 65 do t[i] = true end
  local sum = 0
  for i = 1, n do
    if t[i] then
      sum = sum + i
      if i < n then t[i+1] = false end
    end
  end
  return sum
end
for n = 0, 65 do local k = (n+1)//2 assert(scan(n) == k*k) end
do -- each object holds the one before; the loop runs behind one whose rounds nobody knows
  local n = 0
  for i = 1, 300 * #arg do n = n + i end
  local function new (link) return {link = link} end
  local list
  for i = 1, 64 do list = new(list) end
  function LAST () return list end
  n = 0
  local l = LAST()
  while l do n, l = n + 1, l.link end
  assert(n == 64)
end
