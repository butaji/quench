-- A function that keeps running is compiled inside quench: the compiler's image is mapped then, and the answers stay the same.
local function step(a, b) local t = { a, b } return t[1] % 7 + t[2] end
local function mapped()
  for l in io.lines("/proc/self/status") do
    local kb = l:match("^RssFile:%s*(%d+)")
    if kb then return tonumber(kb) end
  end
end
local first, sum, rounds = mapped(), 0, 0
repeat
  sum = 0
  for i = 1, 100000 do sum = step(i, sum) end
  assert(sum == 300000, sum)
  rounds = rounds + 1
until mapped() > 2 * first or rounds == 200
assert(rounds < 200, "nothing was compiled")
sum = 0
for i = 1, 100000 do sum = step(i, sum) end
assert(sum == 300000, sum)
print("hot function ok")
