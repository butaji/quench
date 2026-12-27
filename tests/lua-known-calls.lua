require "tests.lib.rest" -- Calls between local functions that are written only once are compiled as one piece. The answers are those of Lua 5.4.
local out = {}
local expected = [[
3628800 120.0 true false false
2 2 0 1
5 1 nil 1 4 5
5 2 nil 2 4 5
5 3 nil 3 4 5
1 1 1 2 3 4
2 2 1 2 3 4
3 3 1 2 3 4
g1 g2 g3
h1 h2 h3
2 3
101 102
-4 -5 -6
false attempt to call a nil value (upvalue 'late')
false attempt to call a nil value (upvalue 'late')
false attempt to call a nil value (upvalue 'late')
1 2 3
1 2 3
1 2 3
1 2 3
2 6 12 12
attempt to index a nil value (field 'y')
attempt to index a nil value (field 'y')
attempt to index a nil value (field 'y')
stack overflow
500000500000 55.5 false attempt to sub a 'string' with a 'number']]
local function print(...)
  local t = table.pack(...)
  for i = 1, t.n do t[i] = tostring(t[i]):gsub("^.-%d+: ", "") end
  out[#out + 1] = table.concat(t, " ")
end
local function rep(f, ...) local r for _ = 1, 3 do r = table.pack(f(...)) end return table.concat(r, " ", 1, r.n) end
local function fact(n) if n < 2 then return 1 end return n * fact(n - 1) end
local even, odd
function even(n) if n == 0 then return true end return odd(n - 1) end
function odd(n) if n == 0 then return false end return even(n - 1) end
print(rep(fact, 10), rep(fact, 5.0), tostring(even(10)), tostring(odd(10)), tostring(even(7.0)))
local function two(a, b) return b, a end
local function pass(a, b) return two(a, b) end
local function first(a, b) local x = two(a, b) return x end
local function none() end
local function nones() local x = none() return none() end
print(tostring(select("#", pass(1, 2))), tostring(first(1, 2)), select("#", nones()), select("#", (nones())))
local function va(...) return select("#", ...), ... end
local function callva(a) return va(a, nil, a, 4, 5) end
print(callva(1)); print(callva(2)); print(callva(3))
local function few(a, b, c, d, e) return a, b, c, d, e end
local function callfew(x) return few(x), few(x, 1, 2, 3, 4, 5, 6) end
print(callfew(1)); print(callfew(2)); print(callfew(3))
local g
local function useg(x) return g(x) end
function g(x) return "g" .. x end
print(useg(1), useg(2), useg(3))
function g(x) return "h" .. x end
print(useg(1), useg(2), useg(3))
local function was(x) return x + 1 end
local function caller(x) return was(x) end
print(caller(1), caller(2)); was = function(x) return x + 100 end; print(caller(1), caller(2))
do local function fact(n) return -n end; local function s(n) return fact(n) end; print(s(4), s(5), s(6)) end
local late
local function early(x) return late(x) end
print(pcall(early, 1)); print(pcall(early, 1)); print(pcall(early, 1))
function late(x) return x end
print(early(1), early(2), early(3))
local fs = {}
for i = 1, 3 do local function me(n) if n == 0 then return i end return me(n - 1) end fs[i] = me end
for k = 1, 3 do print(fs[1](k), fs[2](k), fs[3](k)) end
local up = 0
local function bump(n) up = up + n return up end
local function twice(n) bump(n) return bump(n) end
print(twice(1), twice(2), twice(3), up)
local function bad(x) return x.y.z end
local function callbad(x) local r = bad(x) return r end
for _ = 1, 3 do print(select(2, pcall(callbad, {}))) end
local function deep(n) return n + deep(n + 1) end
print((select(2, pcall(deep, 1))):match("stack overflow"))
local function loop(n, acc) if n == 0 then return acc end return loop(n - 1, acc + n) end
print(loop(1000000, 0), loop(10, 0.5), pcall(loop, "x", 0))
_ENV.print("known calls " .. (table.concat(out, "\n") == expected and "ok" or "differ:\n" .. table.concat(out, "\n")))
assert(table.concat(out, "\n") == expected)
