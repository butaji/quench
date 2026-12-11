-- Naive recursive Fibonacci.
local function fib(n)
  if n < 2 then
    return n
  end
  return fib(n - 1) + fib(n - 2)
end

local N = 35
local result = fib(N)
print("fib(" .. N .. ") = " .. result)
