local function sum(o, n)
  local s = 0
  for i = 1, n do s = s + o.b end
  return s
end
print(sum({ a = 1, b = 2 }, 100000))
