-- Warm a function on one tag, then cross its guards repeatedly.
local function f(x)
    if type(x) == "number" then return x + 1 end
    if type(x) == "string" then return #x end
    return x and 1 or 0
end
for i = 1, 20 do assert(f(i) == i + 1) end
for i = 1, 20 do assert(f("abc") == 3) end
for i = 1, 20 do
    assert(f(false) == 0)
    assert(f(true) == 1)
    assert(f(i) == i + 1)
end
-- A logical shift can lose its upper bound when the first negative argument arrives.
do
    local function half(x) return x >> 1 end
    for i = 1, 3000 do assert(half(i) == i // 2) end
    for i = 1, 3000 do assert(half(-i) == (-i >> 1)) end
    assert(half(1 << 30) == 1 << 29)
end
-- A last call takes no room, also behind an `if` and in a loop.
local even, odd
function even(n) if n == 0 then return true end return odd(n - 1) end
function odd(n) while n > 0 do return even(n - 1) end return false end
assert(even(3000000) and not even(3000001))
-- Without end, any other one is an error that can be caught, again and again. (Not on macOS yet.)
if not arg[1] then
    local function deep(n) return 1 + deep(n + 1) end
    for i = 1, 3 do local ok, e = pcall(deep, 1) assert(not ok and e == "stack overflow") end
end
-- Five values that may be of any kind go round in two loops: more than the inner one had room for when it began.
local function round(a, b, c, d, e)
    for i = 1, 120 do
        for j = 1.0, 6 do
            e = e + j
            e = a
            a = b
            if b > 1e6 or b < -1e6 then b = 0.5 end
            if c > 1e6 or c < -1e6 then c = 2 end
            if d > 1e6 or d < -1e6 then d = 0 end
            if e > 1e6 or e < -1e6 then e = 1 end
        end
    end
    return a, b, c, d, e
end
for i = 1, 12 do local a, b, c, d, e = round(1, -1, -1, 0.0, 1) assert(a == -1 and b == -1 and c == -1 and d == 0 and e == -1) end
for i = 1, 12 do local a, b, c, d, e = round(7, 0, 2, 0.0, 0) assert(a == 0 and b == 0 and c == 2 and d == 0 and e == 0) end
do -- a running loop is compiled for what its closure has caught: another closure of the same function has caught another
  local function loops(f, g) return function(n) local s = 0 for i = 1, n do s = s + f(i) if i == n // 2 then g() end end return s end end
  local seen = 0
  local function one() return 1 end
  local function two(x) return 2 * x end
  local function note() seen = seen + 1 end
  local a, b, c = loops(one, note), loops(two, note), loops(math.abs, note)
  for i = 1, 3 do
    assert(a(60000) == 60000) assert(b(60000) == 60000 * 60001) assert(c(60000) == 30000 * 60001) assert(loops(two, one)(50000) == 50000 * 50001)
  end
  assert(seen == 9)
  local function map(f, n) local s = 0 for i = 1, n do s = s + f(i) end return s end
  local abs, sign = math.abs, function(x) return -x end
  for i = 1, 3 do assert(map(abs, 60000) == 30000 * 60001) assert(map(sign, 60000) == -30000 * 60001) assert(map(math.floor, 60000) == 30000 * 60001) end
end
do -- texts are the same if all their bytes are
  local parts = {"", "a", "ab", "abcdefg", "abcdefgh", "abcdefghi", "abcdefgh\0", "ab\0", "abcdefghijklmnop", "abcdefghijklmnopq", ("x"):rep(40), ("x"):rep(39) .. "y"}
  local function made(s) return s:sub(1, #s // 2) .. s:sub(#s // 2 + 1) end
  for i = 1, #parts do for j = 1, #parts do assert((made(parts[i]) == made(parts[j])) == (i == j)) assert((parts[i] ~= made(parts[j])) == (i ~= j)) end end
end
do -- what a constructor writes is known behind it, whatever kinds the values are of
  local function made(i, v)
    local list, few = {i, v, i + 1}, {v, nil, i}
    list[4], list[#list + 1] = v, i
    local pair = {x = v, y = i}
    pair.z, few[2] = pair.x, i
    local sum = 0
    for _, w in ipairs(list) do if type(w) == "number" then sum = sum + w end end
    return sum, #list, pair.z, few[1], few[2], few[3], pair.y, list[3]
  end
  local kinds = {1, 2.5, "t", false, {}, 1 << 50, print}
  for round = 1, 3 do for k = 1, #kinds do for i = 1, 400 do
    local v = kinds[(i > 390 and i or k) % #kinds + 1]
    local sum, n, z, a, b, c, y, last = made(i, v)
    assert(sum == i + i + 1 + (n == 5 and i or 0) + (type(v) == "number" and v * 2 or 0) or n ~= 5)
    assert(n == 5 or n == 4) assert(z == v and a == v and b == i and c == i and y == i and last == i + 1)
  end end end
end
do -- texts joined and cut at every place within their words
  local whole = "abcdefghijklmnopqrstuvwxyz\0\255\128ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789"
  for round = 1, 2 do for n = 0, 40 do for m = 0, 25 do
    local a, b = whole:sub(1, n), whole:sub(n + 1, n + m)
    local both = a .. b
    assert(#both == n + m and both == whole:sub(1, n + m) and ("<" .. both .. ">"):sub(2, -2) == both)
    assert(both:byte(-1) == (n + m > 0 and whole:byte(n + m) or nil) and ({[both] = 1})[whole:sub(1, n + m)] == 1)
  end end end
end
print("guards ok")

-- What a class holds may change while others count on it.
do
    local A = {} function A.new(x) return setmetatable({x = x}, {__index = A}) end
    function A:get() return self.x end function A:who() return "A" end
    local B = setmetatable({}, {__index = A}) function B.new(x) return setmetatable({x = x}, {__index = B}) end
    function B:who() return "B" end
    local C = {} C.__index = C function C:who() return "C" end function C:get() return -1 end
    local function run(o, n)
        local s, w = 0
        for _ = 1, n do s = s + o:get() w = o:who() if o.zz then s = s + 1000 end end
        return s .. w
    end
    local a, b, c = A.new(1), B.new(2), setmetatable({}, C)
    local function all(want) local got = run(a, 10) .. run(b, 10) .. run(c, 10) assert(got == want, got) end
    for _ = 1, 300 do all("10A20B-10C") end
    function A:get() return 7 end all("70A70B-10C")
    function B:get() return 8 end all("70A80B-10C")
    B.get = nil all("70A70B-10C")
    A.zz = true all("10070A10070B-10C")
    B.zz = false all("10070A70B-10C")
    C.__index = A all("10070A70B10070A")
    setmetatable(a, C) all("10070A70B10070A")
    C.zz, C.__index = nil, C setmetatable(B, {__index = C}) all("-10C-10B-10C")
    local m = {__index = A} local d = setmetatable({x = 9}, m)
    assert(run(d, 3) == "3021A") m.__index = B assert(run(d, 3) == "-3B")
    setmetatable(d, nil) assert(not pcall(run, d, 3))
    local function hot(o, n)
        local s = 0
        for i = 1, n do if i == 5000 then function A:get() return 100 end end s = s + o:get() end
        return s
    end
    assert(hot(A.new(1), 10000) == 4999 * 7 + 5001 * 100)
end
-- a method of texts is looked up once, until somebody writes another
do
    local function cut(s, n) local r for i = 1, n do r = s:sub(1, 2) end return r end
    local sub = string.sub
    assert(cut("hello", 100) == "he" and cut("hello", 100000) == "he")
    string.sub = function(s, a, b) return "X" .. sub(s, a, b) end
    assert(cut("hello", 1000) == "Xhe")
    string.sub = sub
    assert(cut("hello", 100000) == "he" and cut({sub = function() return 5 end}, 3) == 5 and not pcall(cut, 5, 3) and cut("a", 3) == "a")
end
-- a list that grows beside a key that is no place of it, and one that reaches keys written before
do
    local t = {[0] = 5} for i = 1, 10 do t[i] = i end assert(#t == 10 and t[0] == 5 and t[10] == 10)
    local u = {} u[-3] = 1 u[5] = 5 u[3] = 3 for i = 1, 4 do u[i] = u[i] or i * 10 end
    assert(#u == 5 and u[3] == 3 and u[4] == 40 and u[-3] == 1) u[6] = 6 assert(#u == 6)
    local w = {} w[100] = 1 w[0] = 0 for i = 1, 99 do w[i] = i end assert(#w == 100) w[101] = 2 assert(#w == 101 and w[0] == 0)
    local id = {[t] = 1, [u] = 2, [w] = 3} assert(id[t] == 1 and id[u] == 2 and id[w] == 3)
end
-- an argument that was a table until now is nil: nothing is read from it behind a call either
do
    local M, P = {__index = function() return 5 end}, {x = 1, y = 2}
    local function f(a, b, c, d) local s = 0 if type(d) == "number" then s = s + d end if type(c) == "table" then s = s + (c.x or 0) end return s end
    local function g(a, b, c) return f(c, a, a, a, b) end
    local s = 0
    for i = 1, 2500 do s = s + g(P, nil, "s") end
    for i = 1, 700 do s = s + f(setmetatable({x = 4}, M), setmetatable({x = 4}, M), nil, P) end
    assert(s == 2500)
end
-- A caller that learns a single result must still handle another callee and other return paths.
do
    local function one(x) return x end
    local function several(x) if x then return x, 2 end end
    local function pass(f, x) return f(x) end
    local function check(f, x, n)
        local a, b = pass(f, x)
        assert(select("#", pass(f, x)) == n and a == x and b == (n == 2 and 2 or nil))
    end
    for i = 1, 4000 do check(one, i, 1) end
    for i = 1, 4000 do check(several, i, 2) check(several, nil, 0) check(one, nil, 1) end
end
-- A remembered call must still supply nil to the last parameter after warmup.
do
    local function sixth(a, b, c, d, e, f) return f end
    for i = 1, 8000 do assert(sixth(i, 2, 3, 4) == nil) end
end
-- Change a recursive argument across both ends of the observed integer range.
do
    local function step(x, d, n)
        if n == 0 then return x end
        return step(x + d, d, n - 1)
    end
    for i = 1, 3000 do assert(step(i, 1, 4) == i + 4) end
    assert(step(1073741822, 1, 2) == 1073741824)
    assert(step(-1073741823, -1, 2) == -1073741825)
end
-- A fused comparison passes x across a constant. Both arms still read x.
do
    local function field(t)
        local x = t.a
        if x < 10 then return x + 100 end
        return x
    end
    for i = 1, 200 do assert(field({a=i}) == (i < 10 and i+100 or i)) end
end
-- What the rows of a callee say of its result holds on each way out of it, whatever came before: each of these gives a table for a long time.
do
    local far, odd, M = 3000, 0, {}
    local function a(k, d) if d > 0 then local r = {v = a(k, d - 1)} if not r.v then odd = odd + 1 end end if k > far then return nil end return {k} end
    local function b(k, d) if d > 0 then local r = {v = b(k, d - 1)} if r.v == false then odd = odd + 1 end end if k > far then return false else return {k} end end
    local function c(k, d)
        if d > 0 then local r = c(k, d - 1) local l = {v = r} if type(l.v) == "number" and r + 1 == k + 1 then odd = odd + 1 end end
        local t = {k} for i = 1, 2 do if k > far and i == 2 then t = k * 1 else t = {k} end end return t
    end
    local function e(k, d)
        if d > 0 then local r = e(k, d - 1) if k > far and r + 1 == 6 then odd = odd + 1 end end
        local t, u = {k}, {k} if k > far then u = 5 end for i = 1, 2 do t = u end return t
    end
    local function g(k, d) if d > 0 then local r = g(k, d - 1) if type(r) == "number" then odd = odd + 1 end end if k > far then return k end return {k} end
    local function h(k, d, ...) if d > 0 then local r = {v = h(k, d - 1, ...)} if r.v == 5 then odd = odd + 1 end end if k > far then return ... end return {k} end
    local function m(k, d)
        if d > 0 then local r = {v = m(k, d - 1)} if r.v == nil then odd = odd + 1 end end
        local t = {k} while true do if k > far then t = nil break end if t then break end end return t
    end
    local function n(k, d) if d > 0 then local r = {v = n(k, d - 1)} if r.v == 2 then odd = odd + 1 end end if k > far then return select(2, k, 2) end return {k} end
    local function p(k, d) if d > 0 then local r = p(k, d - 1) if k > far and r + 1 == 6 then odd = odd + 1 end end local t, u, w = 5, {k} if k > far then u = t end w = u return w end
    local function o(k, d)
        if d > 0 then local r = {v = o(k, d - 1)} assert(r.v[1] == k) end
        if k > far then error(k, 0) end if k % 7 == 0 and coroutine.isyieldable() then coroutine.yield(k) end return {k}
    end
    local function q(k, d) if d > 0 then local r = {v = q(k, d - 1)} if not r.v then odd = odd + 1 end end local t if k == 0 then return {} end if k > far then t = nil else t = {k} end return t end
    M.q, M.a, M.b, M.c, M.e, M.g, M.h, M.m, M.n, M.p = q, a, b, c, e, g, h, m, n, p
    for k = 1, far do
        local t = {a = M.a(k, 2), b = M.b(k, 2), c = M.c(k, 2), e = M.e(k, 2), g = M.g(k, 2), h = M.h(k, 2, 5, 6), m = M.m(k, 2), n = M.n(k, 2), p = M.p(k, 2), q = M.q(k, 2)}
        assert(t.a[1] + t.b[1] + t.c[1] + t.e[1] + t.g[1] + t.h[1] + t.m[1] + t.n[1] + t.p[1] + t.q[1] == 10 * k and odd == 0)
    end
    for k = far + 1, far + 500 do
        odd = 0
        assert(M.a(k, 2) == nil and M.b(k, 2) == false and M.c(k, 2) == k and M.e(k, 2) == 5 and M.g(k, 2) == k and M.h(k, 2, 5, 6) == 5 and M.m(k, 2) == nil and M.n(k, 2) == 2 and M.p(k, 2) == 5 and M.q(k, 2) == nil)
        assert(odd == 20)
    end
    local co = coroutine.wrap(function() local s = 0 for k = 1, far do s = s + o(k, 2)[1] end return "end", s end)
    local i, x, s = 0 repeat x, s = co() i = i + 1 until x == "end"
    assert(s == far * (far + 1) // 2 and i == 3 * (far // 7) + 1 and select(2, pcall(o, far + 1, 2)) == far + 1)
    a = function(k) return k end
    for k = 1, 50 do assert(a(k, 2) == k) end
end
-- A loop can use a signed integer quotient only while the form and range hold.
do
    local t = {1, 2, 3}
    local alias = t
    for i = 1, 2400 do
        local j = i % 3 + 1
        local n = i - 1200
        alias[j] = i % 61 == 0 and "-3.5" or i % 73 == 0 and -0.0 or n
        local x = t[j]
        assert(math.floor(x / 3) == (i % 61 == 0 and -2 or i % 73 == 0 and 0 or n // 3))
        assert(math.floor(n / 512) == n // 512)
    end
    for _, x in ipairs{-(1 << 51), 1 << 51, 9007199254740993, -9007199254740993} do
        assert(math.floor(x / 3) == math.floor((x + 0.0) / 3))
    end
end
