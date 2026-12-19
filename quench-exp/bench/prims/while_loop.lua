-- awfy primitive: while k < 3 do k = k + 1 end: a while loop with a counter (three steps per outer iteration)
local N = tonumber(arg and arg[1]) or 1000
local x
for i = 1, N do
  local k = 0
  while k < 3 do
    k = k + 1
  end
  x = k
end
print(x)
