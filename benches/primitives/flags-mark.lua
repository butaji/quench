-- Sieve: every multiple of a number up to 5000 is marked, for the primes below 71.
local primes = {2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53, 59, 61, 67}
local flags = {}
for i = 1, 5000 do flags[i] = true end
local n = 0
for r = 1, tonumber(arg[1]) do
  for p = 1, 19 do
    local step = primes[p]
    local k = step + step
    while k <= 5000 do
      flags[k] = false
      k = k + step
    end
  end
  if not flags[r % 5000 + 1] then n = n + 1 end
end
print(n)
