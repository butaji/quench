-- known local functions, unfolded at their calls
local function two(a) return a + 1, a + 2 end
local function none() end
local function va(...) return select('#', ...) end
local function opt(a, b) if b then return b end return a end
local function early(a) if a > 5 then return 'big', a end end
local up = 0
local function bump(k) up = up + k; return up end
local function err(x) return x.f.g end
local function shadow(a) local two = a; return two end
local function mk(k) local function add(a) return a + k end; local s = 0; for i = 1, 200 do s = s + add(i) end; return s, add end
local out = {}
for r = 1, 3000 do
  local a, b, c = two(r)
  local x = none()
  local n = va(1, nil, nil)
  local p, q = opt(r), opt(r, 'z')
  local e1, e2 = early(r % 10)
  bump(1)
  local t = { two(r) }
  local u = { two(r), 7 }
  local w = (two(r))
  local sh = shadow(r)
  if r % 1000 == 0 then out[#out + 1] = table.concat({ a, b, tostring(c), tostring(x), n, p, q, tostring(e1), tostring(e2), up, #t, #u, w, sh, select('#', none()), select('#', two(1, 2, 3)) }, ' ') end
end
print(table.concat(out, '\n'))
local s1, f1 = mk(3); local s2, f2 = mk(10); print(s1, s2, f1(1), f2(1))
local function loop(n) local ok, m; for i = 1, n do ok, m = pcall(function() local z = err({}) end) end return ok, (tostring(m):gsub('^.-:', '')) end
print(loop(3000))
local co = coroutine.wrap(function() local function y(v) return coroutine.yield(v), v end; local s = 0; for i = 1, 500 do local a, b = y(i); s = s + a + b end return 'done', s end)
local v = co(); local k = 0; while v ~= 'done' do k = k + 1; v = co(k) end; print(v, k)
