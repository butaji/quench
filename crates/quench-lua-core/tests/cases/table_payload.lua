local function f(n)
  if n > 2 then error({code = n}, 0) end
  return n
end
local function g(n) return f(n) * 2 end
local ok, e = pcall(g, 5)
print(ok, type(e), e.code)
print(pcall(g, 1))
local function h(n)
  local ok2, e2 = pcall(g, n)
  if not ok2 then return "caught " .. e2.code end
  return "fine " .. e2
end
print(h(1), h(9))
print(pcall(error, {x = 1}, 0) == false)
