-- What went wrong once in Lua programs, and loops that get hot in every way a loop can end. Says nothing when all is right.
local a, b
a = 1
local function counter() local n, m n = 2 m = n return function() n = n + 1 return n, m end end
local n, m = counter()()
assert(a == 1 and b == nil and n == 3 and m == 2 and _G.a == nil and _G.n == nil)

local function returns(n) local i = 0 while true do i = i + 1 if i > n then return i end end end
local function breaks(n)
  local i, s = 0, 0
  while i < n do i = i + 1 if i % 4001 == 0 then break end for j = 1, 3 do s = s + j end end
  return i, s
end
local function walks(t) local c = 0 while t do c = c + 1 t = t.next end return c end
local function repeats(n) local a = n repeat local b = a a = a - 1 if b == 5 then return b, a end until a < 0 return "end" end
local list
for i = 1, 3000 do list = {next = list} end
for r = 1, 4 do
  assert(returns(5000) == 5001 and walks(list) == 3000 and repeats(2) == "end")
  local i, s = breaks(10000)
  local x, y = repeats(3000)
  assert(i == 4001 and s == 24000 and x == 5 and y == 4)
end
