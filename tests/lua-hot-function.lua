-- A function that keeps running is compiled while it runs: its code comes from the compiler beside the program, and the answers stay the same.
local function step(a, b) local t = { a, b } return t[1] % 7 + t[2] end
local function executable()
  local n = 0
  for l in io.lines("/proc/self/maps") do
    local from, to = l:match("^(%x+)%-(%x+) ..x")
    if from then n = n + tonumber(to, 16) - tonumber(from, 16) end
  end
  return n
end
local first, sum, rounds = executable(), 0, 0
repeat
  sum = 0
  for i = 1, 100000 do sum = step(i, sum) end
  assert(sum == 300000, sum)
  rounds = rounds + 1
until executable() > first or rounds == 200
assert(rounds < 200, "nothing was compiled")
sum = 0
for i = 1, 100000 do sum = step(i, sum) end
assert(sum == 300000, sum)
print("hot function ok")
