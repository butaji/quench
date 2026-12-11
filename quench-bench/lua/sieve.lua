-- Sieve of Eratosthenes
local function sieve(limit, iters)
  local count = 0
  for iter = 1, iters do
    local flags = {}
    for i = 2, limit do
      flags[i] = true
    end
    count = 0
    for i = 2, limit do
      if flags[i] then
        count = count + 1
        local j = i + i
        while j <= limit do
          flags[j] = false
          j = j + i
        end
      end
    end
  end
  return count
end

print(sieve(50000, 10))
