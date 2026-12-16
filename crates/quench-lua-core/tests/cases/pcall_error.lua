print(pcall(function() error("boom", 0) end))
print(pcall(function(a, b) return a + b end, 2, 3))
print(pcall(error, {code = 7}) == false)
local ok, e = pcall(function() local t = nil; return t.x end)
print(ok)
print(pcall(function()
  for i = 1, 5 do
    if i == 3 then error("at " .. i, 0) end
  end
end))
print(pcall(function() return false, "value" end))
print(pcall(pcall, error, "nested"))
local function risky(n)
  if n > 2 then error("too big", 0) end
  return n
end
for i = 1, 4 do
  local ok2, v = pcall(risky, i)
  io.write(tostring(ok2), ":", tostring(v), " ")
end
print()
print(select('#', pcall(function() end)))
