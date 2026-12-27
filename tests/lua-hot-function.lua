-- A function that keeps running is compiled while it runs, never with --no-jit, and the answers stay the same. tests/results.sh looks whether machine code was made.
local function step(a, b) local t = { a, b } return t[1] % 7 + t[2] end
local function other(a, b) local t = { x = a, y = b } return t.x % 7 + t.y end
local sum
local function hot(f)
  for _ = 1, 60 do
    sum = 0
    for i = 1, 100000 do sum = f(i, sum) end
    assert(sum == 300000, sum)
  end
end
hot(step)
hot(other)
sum = 0
for i = 1, 100000 do sum = step(i, sum) end
assert(sum == 300000, sum)
print("hot function ok")
