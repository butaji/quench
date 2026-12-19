-- int_divmod primitive: integer floor division and modulo, both on unboxed integers with a
-- nonnegative and a negative dividend (the sign-correcting paths of both operators).
local N = tonumber(arg and arg[1]) or 1000
local x = 0
for i = 1, N do
  x = x + (i - N // 2) // 3 + (i - N // 2) % 5
end
print(x)
