-- Nested numeric loops with integer arithmetic.
local MOD = 1000000007
local N = 4500
local total = 0
local odd = 0
for i = 1, N do
  for j = 1, N do
    total = (total + i * j + (i % 7) - (j // 3)) % MOD
    if (i + j) % 2 == 1 then
      odd = odd + 1
    end
  end
end
print("total = " .. total)
print("odd pairs = " .. odd)
