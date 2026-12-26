-- A function that keeps running is compiled while it runs: the answers stay the same.
local function step(a, b) local t = { a, b } return t[1] % 7 + t[2] end
local function executable()
  local f = io.open("/proc/self/maps")
  if not f then return nil end
  local n = 0
  for l in f:lines() do
    local from, to = l:match("^(%x+)%-(%x+) ..x")
    if from then n = n + tonumber(to, 16) - tonumber(from, 16) end
  end
  f:close()
  return n
end
local function other(a, b) local t = { x = a, y = b } return t.x % 7 + t.y end
-- The first growth can be the compiler itself, so a second function has to grow the program as well.
local sum
local function compiled(f)
  local first, rounds = executable(), 0
  repeat
    sum = 0
    for i = 1, 100000 do sum = f(i, sum) end
    assert(sum == 300000, sum)
    rounds = rounds + 1
  until (first and executable() > first) or (not first and rounds == 2) or rounds == 200
  if first then assert(rounds < 200, "nothing was compiled") end
end
compiled(step)
compiled(other)
sum = 0
for i = 1, 100000 do sum = step(i, sum) end
assert(sum == 300000, sum)
print("hot function ok")
