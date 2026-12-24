local N, n = 100000, 0
for i = 1, N do
  local mt = {__gc = function() n = n + 1 end}
  local t = setmetatable({}, mt)
  if i % 2 == 0 then setmetatable(t, mt) end
end
for i = 1, 4 do collectgarbage() end
print(n == N and "ok" or n)
