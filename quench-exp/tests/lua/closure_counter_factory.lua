local function acc(total)
  return function(n) total = total + n; return total end
end
local a, b = acc(0), acc(100)
print(a(1), a(2), b(1), a(3), b(0))
