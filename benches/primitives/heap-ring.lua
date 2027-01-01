local capacity, value_mod, sum_mod = 16384, 100003, 1000000007
local rounds = tonumber(arg[1]) or 0
local ring, sum = {}, 0
for i = 0, rounds - 1 do
  local at = (i % capacity) + 1
  local old = ring[at]
  local a = ((old and old.a or i % value_mod) + i) % value_mod
  local b = ((old and old.b or 0) + a + 3) % value_mod
  local c = ((old and old.c or 0) + b + 7) % value_mod
  local next = {a = a, b = b, c = c}
  sum = (sum * 17 + a + 3 * b + 5 * c) % sum_mod
  ring[at] = next
end
print(string.format("%d", sum))
