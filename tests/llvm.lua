-- Keep the input dynamic so wrapping, comparison, division, shifts and
-- floating-point instructions survive specialization. Tail calls must
-- also work without LLVM's optimizer.
local n = assert(tonumber(arg[1]))
local function down(k)
  if k == 0 then return true end
  return down(k - 1)
end
assert(down(n))
local x = math.maxinteger + n
assert(x == math.mininteger + n - 1)
assert((x ~ -1) == ~x and (x >> 63) == 1 and (x << 64) == 0)
assert((x % 97) + (x // 97) * 97 == x)
local a = math.sqrt(n + 0.25)
assert(math.floor(a) == 316 and math.floor(-a) == -317)
local t = {}
for i = 1, 1000 do t[i] = {a + i, x - i} end
collectgarbage()
assert(t[900][1] == a + 900 and t[900][2] == x - 900)
