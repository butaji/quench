-- Sieve of Eratosthenes using an array of booleans.
local function sieve(n)
  local is_prime = {}
  for i = 1, n do
    is_prime[i] = true
  end
  is_prime[1] = false
  local i = 2
  while i * i <= n do
    if is_prime[i] then
      for j = i * i, n, i do
        is_prime[j] = false
      end
    end
    i = i + 1
  end
  return is_prime
end

local N = 8000000
local flags = sieve(N)
local count, sum, last = 0, 0, 0
for k = 1, N do
  if flags[k] then
    count = count + 1
    sum = sum + k
    last = k
  end
end

print("primes up to " .. N .. ": " .. count)
print("sum of primes: " .. sum)
print("largest prime: " .. last)
